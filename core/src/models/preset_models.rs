use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
#[cfg(feature = "specta")]
use specta::Type;

use crate::models::config::ModelFileConfig;

const PRESET_MODELS_JSON: &str = include_str!("preset-models.json");
pub const DEFAULT_SENSEVOICE_INT8_MODEL_ID: &str =
    "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17";
pub const DEFAULT_SENSEVOICE_FP32_MODEL_ID: &str =
    "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17";
pub const DEFAULT_WHISPER_TURBO_MODEL_ID: &str = "sherpa-onnx-whisper-turbo";

pub const DEFAULT_VAD_MODEL_ID: &str = "firered-vad";
pub const DEFAULT_PUNCTUATION_MODEL_ID: &str = "firered-punc-q8w";

/// Compatible VAD preset IDs in default fallback priority order.
pub const COMPATIBLE_VAD_MODEL_IDS: &[&str] = &[
    DEFAULT_VAD_MODEL_ID,
    "silero-v5-vad",
    "silero-v6-vad",
    "fsmn-vad",
    "silero-vad",
];

/// Compatible punctuation preset IDs in default fallback priority order.
/// Excludes language-specific models (such as `sherpa-onnx-online-punct-en-2024-08-06`)
/// so automatic fallback never binds an English-only punctuator to non-English ASR models.
pub const COMPATIBLE_PUNCTUATION_MODEL_IDS: &[&str] = &[
    DEFAULT_PUNCTUATION_MODEL_ID,
    "punct-pcs-47lang-int8",
    "punct-xlm-roberta-47lang-int8",
    "sherpa-onnx-punct-ct-transformer-zh-en-vocab272727-2024-04-12",
];

/// Default model rules used when a preset omits explicit requirements.
pub const DEFAULT_MODEL_RULES: ModelRules = ModelRules {
    requires_vad: true,
    requires_punctuation: false,
    timestamp_support_hint: None,
    initial_refresh_rate_ms: None,
};

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct PresetModelArtifact {
    pub url: String,
    pub filename: String,
    /// Present when the published file has a known integrity hash.
    pub sha256: Option<String>,
    /// Exact byte size when known; archives publish without one.
    #[cfg_attr(feature = "specta", specta(type = Option<specta_typescript::Number>))]
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "lowercase")]
pub enum TimestampSupportHint {
    Token,
    Segment,
    Unknown,
}

/// Companion-model requirements for a preset model.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct ModelRules {
    pub requires_vad: bool,
    pub requires_punctuation: bool,
    pub timestamp_support_hint: Option<TimestampSupportHint>,
    pub initial_refresh_rate_ms: Option<u32>,
}

/// Curated 1-5 quality hints rendered on model cards across desktop and mobile.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct ModelRatings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accuracy: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<u8>,
}

/// Curated family-level marks shown as tags and used by label filters.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "lowercase")]
pub enum ModelLabel {
    Accurate,
    Lite,
}

/// How a model handles ASR language selection.
///
/// Drives which options clients may offer in their language pickers:
/// - [`LanguageMode::Selectable`]: `auto` plus every entry of `languages`
/// - [`LanguageMode::Auto`]: `auto` only (the model detects language itself)
/// - [`LanguageMode::Fixed`]: the single language in `languages` only
/// - [`LanguageMode::None`]: not a speech-recognition model; no picker
#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "lowercase")]
pub enum LanguageMode {
    /// The engine accepts an explicit language parameter.
    Selectable,
    /// The engine ignores language overrides and detects language itself.
    Auto,
    /// The engine always recognizes its single supported language.
    Fixed,
    /// Not applicable (companion models such as VAD or speaker diarization).
    #[default]
    None,
}

impl LanguageMode {
    /// Returns true when callers may pass a non-`auto` language to this model.
    pub fn supports_language_selection(&self) -> bool {
        matches!(self, LanguageMode::Selectable)
    }
}

/// Shared preset metadata consumed by the GUI, CLI, and future bindings.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetModel {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(rename = "type")]
    pub model_type: String,
    pub modes: Option<Vec<String>>,
    /// All languages the model can recognize, sorted ascending ISO 639 codes
    /// (`yue` covers Cantonese). Empty for non-ASR models.
    pub languages: Vec<String>,
    pub language_mode: LanguageMode,
    pub size: String,
    #[serde(default)]
    pub artifacts: Vec<PresetModelArtifact>,
    pub is_recommended: Option<bool>,
    pub is_archive: Option<bool>,
    pub filename: Option<String>,
    pub engine: Option<String>,
    pub ratings: Option<ModelRatings>,
    #[serde(default)]
    pub labels: Vec<ModelLabel>,
    pub rules: Option<ModelRules>,
    pub file_config: Option<ModelFileConfig>,
    pub group_id: Option<String>,
    pub version_label: Option<String>,
}

static PRESET_MODELS: OnceLock<Vec<PresetModel>> = OnceLock::new();

/// Returns the parsed shared preset metadata.
pub fn preset_models() -> &'static [PresetModel] {
    PRESET_MODELS
        .get_or_init(|| {
            serde_json::from_str(PRESET_MODELS_JSON)
                .expect("shared preset models JSON should be valid")
        })
        .as_slice()
}

/// Canonical alias mappings for preset models, verified against `preset-models.json`.
pub const PRESET_MODEL_ALIASES: &[(&str, &str)] = &[
    ("whisper-turbo", DEFAULT_WHISPER_TURBO_MODEL_ID),
    ("whisper-large-v3", "sherpa-onnx-whisper-large-v3"),
    (
        "whisper-medium-aishell",
        "sherpa-onnx-whisper-medium-aishell",
    ),
    ("sensevoice", DEFAULT_SENSEVOICE_INT8_MODEL_ID),
    ("sensevoice-int8", DEFAULT_SENSEVOICE_INT8_MODEL_ID),
    ("sensevoice-fp32", DEFAULT_SENSEVOICE_FP32_MODEL_ID),
    (
        "paraformer",
        "sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en-int8",
    ),
    (
        "paraformer-trilingual",
        "sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en-int8",
    ),
    (
        "paraformer-int8",
        "sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en-int8",
    ),
    (
        "paraformer-fp32",
        "sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en",
    ),
    ("qwen3-asr-0.6b", "qwen3-asr-0.6b-q8-gguf"),
    ("qwen3-asr-1.7b", "qwen3-asr-1.7b-q8-gguf"),
    ("confucius4-r2t2", "confucius4-r2t2-q8-gguf"),
    ("confucius4-r2t2-q8", "confucius4-r2t2-q8-gguf"),
    ("confucius4-r2t2-f16", "confucius4-r2t2-f16-gguf"),
    ("r2t2", "confucius4-r2t2-q8-gguf"),
    ("firered", "sherpa-onnx-fire-red-asr2-zh_en-int8-2026-02-26"),
    (
        "firered-int8",
        "sherpa-onnx-fire-red-asr2-zh_en-int8-2026-02-26",
    ),
    ("firered-fp32", "sherpa-onnx-fire-red-asr2-zh_en-2026-02-26"),
    (
        "firered-ctc",
        "sherpa-onnx-fire-red-asr2-ctc-zh_en-int8-2026-02-25",
    ),
    (
        "firered-ctc-int8",
        "sherpa-onnx-fire-red-asr2-ctc-zh_en-int8-2026-02-25",
    ),
    (
        "firered-ctc-fp32",
        "sherpa-onnx-fire-red-asr2-ctc-zh_en-2026-02-25",
    ),
    ("rumble", "sherpa-onnx-rumble-2-flash-int8-2026-12-04"),
    (
        "rumble-2-flash",
        "sherpa-onnx-rumble-2-flash-int8-2026-12-04",
    ),
    (
        "rumble-2-flash-int8",
        "sherpa-onnx-rumble-2-flash-int8-2026-12-04",
    ),
    (
        "rumble-2-flash-fp32",
        "sherpa-onnx-rumble-2-flash-2026-12-04",
    ),
    (
        "parakeet-ultra",
        "sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra-int8",
    ),
    (
        "parakeet-ultra-int8",
        "sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra-int8",
    ),
    (
        "parakeet-ultra-fp32",
        "sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra",
    ),
    (
        "parakeet-redux",
        "sherpa-onnx-nemo-parakeet-tdt-0.6b-redux-int8",
    ),
    (
        "parakeet-redux-int8",
        "sherpa-onnx-nemo-parakeet-tdt-0.6b-redux-int8",
    ),
    (
        "parakeet-redux-fp32",
        "sherpa-onnx-nemo-parakeet-tdt-0.6b-redux",
    ),
    (
        "parakeet-unified",
        "sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-streaming-240ms",
    ),
    (
        "parakeet-unified-240ms",
        "sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-streaming-240ms",
    ),
    (
        "parakeet-unified-240ms-int8",
        "sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-streaming-240ms",
    ),
    (
        "parakeet-unified-240ms-fp32",
        "sherpa-onnx-nemo-parakeet-unified-en-0.6b-streaming-240ms",
    ),
    (
        "parakeet-unified-1120ms",
        "sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-streaming-1120ms",
    ),
    (
        "parakeet-unified-1120ms-int8",
        "sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-streaming-1120ms",
    ),
    (
        "parakeet-unified-1120ms-fp32",
        "sherpa-onnx-nemo-parakeet-unified-en-0.6b-streaming-1120ms",
    ),
    ("haas-ja", "sherpa-onnx-nemo-haas-ja-v1.5-int8"),
    ("haas-ja-v1.5", "sherpa-onnx-nemo-haas-ja-v1.5-int8"),
    ("haas-ja-v1.5-int8", "sherpa-onnx-nemo-haas-ja-v1.5-int8"),
    ("haas-ja-v1.0", "sherpa-onnx-nemo-haas-ja-v1.0-int8"),
    ("haas-ja-v1.0-int8", "sherpa-onnx-nemo-haas-ja-v1.0-int8"),
    ("haas-ja-int8", "sherpa-onnx-nemo-haas-ja-v1.5-int8"),
    ("haas-ja-v1.0-fp32", "sherpa-onnx-nemo-haas-ja-v1.0"),
    ("haas-ja-fp32", "sherpa-onnx-nemo-haas-ja-v1.0"),
    ("funasr-nano", "sherpa-onnx-funasr-nano-int8-2025-12-30"),
    (
        "funasr-nano-int8",
        "sherpa-onnx-funasr-nano-int8-2025-12-30",
    ),
    (
        "funasr-nano-fp16",
        "sherpa-onnx-funasr-nano-fp16-2025-12-30",
    ),
    ("funasr-nano-fp32", "sherpa-onnx-funasr-nano-2025-12-30"),
    (
        "moonshine",
        "sherpa-onnx-moonshine-base-zh-quantized-2026-02-27",
    ),
    (
        "moonshine-tiny",
        "sherpa-onnx-moonshine-tiny-en-quantized-2026-02-27",
    ),
    (
        "moonshine-base-en",
        "sherpa-onnx-moonshine-base-en-quantized-2026-02-27",
    ),
    (
        "moonshine-base-zh",
        "sherpa-onnx-moonshine-base-zh-quantized-2026-02-27",
    ),
    (
        "moonshine-base-ja",
        "sherpa-onnx-moonshine-base-ja-quantized-2026-02-27",
    ),
    (
        "moonshine-tiny-ja",
        "sherpa-onnx-moonshine-tiny-ja-quantized-2026-02-27",
    ),
    (
        "moonshine-tiny-ko",
        "sherpa-onnx-moonshine-tiny-ko-quantized-2026-02-27",
    ),
    (
        "moonshine-base-es",
        "sherpa-onnx-moonshine-base-es-quantized-2026-02-27",
    ),
    (
        "moonshine-base-ar",
        "sherpa-onnx-moonshine-base-ar-quantized-2026-02-27",
    ),
    (
        "moonshine-base-vi",
        "sherpa-onnx-moonshine-base-vi-quantized-2026-02-27",
    ),
    (
        "moonshine-base-uk",
        "sherpa-onnx-moonshine-base-uk-quantized-2026-02-27",
    ),
    (
        "canary",
        "sherpa-onnx-nemo-canary-180m-flash-en-es-de-fr-int8",
    ),
    (
        "canary-180m",
        "sherpa-onnx-nemo-canary-180m-flash-en-es-de-fr-int8",
    ),
    (
        "canary-180m-int8",
        "sherpa-onnx-nemo-canary-180m-flash-en-es-de-fr-int8",
    ),
    (
        "canary-180m-fp32",
        "sherpa-onnx-nemo-canary-180m-flash-en-es-de-fr",
    ),
    ("canary-1b", "sherpa-onnx-nemo-canary-1b-en-es-de-fr-int8"),
    (
        "canary-1b-int8",
        "sherpa-onnx-nemo-canary-1b-en-es-de-fr-int8",
    ),
    ("canary-1b-fp16", "sherpa-onnx-nemo-canary-1b-en-es-de-fr"),
    ("canary-1b-fp32", "sherpa-onnx-nemo-canary-1b-en-es-de-fr"),
    ("firered-punc", "firered-punc-q8w"),
    ("fireredpunc", "firered-punc-q8w"),
    (
        "ct-transformer",
        "sherpa-onnx-punct-ct-transformer-zh-en-vocab272727-2024-04-12",
    ),
    (
        "punct-ct-transformer",
        "sherpa-onnx-punct-ct-transformer-zh-en-vocab272727-2024-04-12",
    ),
    ("punct-47lang", "punct-pcs-47lang-int8"),
    ("pcs-47lang", "punct-pcs-47lang-int8"),
    ("punct-xlm-roberta", "punct-xlm-roberta-47lang-int8"),
    ("xlm-roberta-punct", "punct-xlm-roberta-47lang-int8"),
    ("online-punct", "sherpa-onnx-online-punct-en-2024-08-06"),
    (
        "online-punctuation",
        "sherpa-onnx-online-punct-en-2024-08-06",
    ),
    ("punctuation", DEFAULT_PUNCTUATION_MODEL_ID),
    ("punct", DEFAULT_PUNCTUATION_MODEL_ID),
    ("firered-vad", "firered-vad"),
    ("fireredvad", "firered-vad"),
    ("vad", DEFAULT_VAD_MODEL_ID),
    ("ten-vad", DEFAULT_VAD_MODEL_ID),
];

/// Resolves an alias or canonical model identifier to its canonical preset model ID.
pub fn canonical_preset_model_id(alias_or_id: &str) -> Option<&'static str> {
    let trimmed = alias_or_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    // 1. Direct match with preset model ID
    if let Some(model) = preset_models().iter().find(|m| m.id == trimmed) {
        return Some(&model.id);
    }
    // 2. Direct match with alias (case-insensitive)
    for &(alias, canonical) in PRESET_MODEL_ALIASES {
        if alias.eq_ignore_ascii_case(trimmed) {
            return Some(canonical);
        }
    }
    // 3. Match without "sherpa-onnx-" prefix against alias
    if let Some(stripped) = trimmed.strip_prefix("sherpa-onnx-") {
        for &(alias, canonical) in PRESET_MODEL_ALIASES {
            if alias.eq_ignore_ascii_case(stripped) {
                return Some(canonical);
            }
        }
    }
    None
}

/// Finds a shared preset model by its stable identifier or recognized alias.
pub fn find_preset_model(model_id: &str) -> Option<&'static PresetModel> {
    let canonical = canonical_preset_model_id(model_id)?;
    preset_models().iter().find(|model| model.id == canonical)
}

/// Returns all aliases associated with a canonical preset model identifier.
pub fn aliases_for_preset_model(model_id: &str) -> Vec<String> {
    PRESET_MODEL_ALIASES
        .iter()
        .filter(|(_, canonical)| *canonical == model_id)
        .map(|(alias, _)| alias.to_string())
        .collect()
}

fn levenshtein_distance(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let (m, n) = (a_chars.len(), b_chars.len());
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0; n + 1];

    for i in 1..=m {
        curr[0] = i;
        for j in 1..=n {
            let cost = if a_chars[i - 1] == b_chars[j - 1] {
                0
            } else {
                1
            };
            curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n]
}

/// Computes close-match model suggestions for an unknown model ID.
pub fn suggest_preset_models(input: &str) -> Vec<&'static str> {
    let query = input.trim().to_ascii_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let mut candidates: Vec<(&'static str, usize)> = Vec::new();

    // 1. Alias substring match
    for &(alias, _) in PRESET_MODEL_ALIASES {
        if alias.contains(&query) || query.contains(alias) {
            candidates.push((alias, 1));
        }
    }

    // 2. Preset model ID substring match
    for model in preset_models() {
        let id_lower = model.id.to_ascii_lowercase();
        if id_lower.contains(&query) {
            candidates.push((model.id.as_str(), 2));
        }
    }

    // 3. If no substring matches, compute edit distance against aliases and their parts
    if candidates.is_empty() {
        for &(alias, _) in PRESET_MODEL_ALIASES {
            let dist = levenshtein_distance(&query, alias);
            let part_dist = alias
                .split('-')
                .map(|part| levenshtein_distance(&query, part))
                .min()
                .unwrap_or(usize::MAX);
            let min_d = dist.min(part_dist);
            if min_d <= 2 {
                candidates.push((alias, 10 + min_d));
            }
        }
    }

    candidates.sort_by_key(|&(_, score)| score);
    let mut results = Vec::new();
    for (candidate, _) in candidates {
        if !results.contains(&candidate) {
            results.push(candidate);
            if results.len() >= 3 {
                break;
            }
        }
    }
    results
}

/// Formats a standardized unknown model error message with actionable hints.
pub fn format_unknown_model_error(model_id: &str) -> String {
    let suggestions = suggest_preset_models(model_id);
    if suggestions.is_empty() {
        format!("Unknown model id: {model_id}")
    } else {
        format!(
            "Unknown model id: {model_id}. Did you mean '{}'?",
            suggestions.join("', '")
        )
    }
}

/// Formats a standardized unknown companion model error message with actionable hints.
pub fn format_unknown_companion_model_error(model_id: &str) -> String {
    let suggestions = suggest_preset_models(model_id);
    if suggestions.is_empty() {
        format!("Unknown companion model id: {model_id}")
    } else {
        format!(
            "Unknown companion model id: {model_id}. Did you mean '{}'?",
            suggestions.join("', '")
        )
    }
}
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalogSnapshot {
    pub models_dir: String,
    pub models: Vec<ModelCatalogModel>,
    pub sections: Vec<ModelCatalogSection>,
    pub selection_options: ModelCatalogSelectionOptions,
    pub model_path_by_id: HashMap<String, String>,
    pub model_id_by_normalized_path: HashMap<String, String>,
    pub path_match_tokens: Vec<ModelCatalogPathMatchToken>,
    pub dependency_requests_by_model_id: HashMap<String, Vec<ModelDependencyRequest>>,
    pub restore_defaults: ModelCatalogRestoreDefaults,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "kebab-case")]
pub enum ModelCatalogModelType {
    Zipformer,
    Sensevoice,
    Paraformer,
    Punctuation,
    Vad,
    Itn,
    Whisper,
    FunasrNano,
    FireRedAsr,
    FireRedAsrCtc,
    Dolphin,
    Qwen3Asr,
    ParakeetTdt,
    ParakeetUnified,
    Moonshine,
    SpeakerSegmentation,
    SpeakerEmbedding,
    Omnilingual,
    Alignment,
    Canary,
    OnnxNmt,
}

impl ModelCatalogModelType {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Zipformer => "zipformer",
            Self::Sensevoice => "sensevoice",
            Self::Paraformer => "paraformer",
            Self::Punctuation => "punctuation",
            Self::Vad => "vad",
            Self::Itn => "itn",
            Self::Whisper => "whisper",
            Self::FunasrNano => "funasr-nano",
            Self::FireRedAsr => "fire-red-asr",
            Self::FireRedAsrCtc => "fire-red-asr-ctc",
            Self::Dolphin => "dolphin",
            Self::Qwen3Asr => "qwen3-asr",
            Self::ParakeetTdt => "parakeet-tdt",
            Self::ParakeetUnified => "parakeet-unified",
            Self::Moonshine => "moonshine",
            Self::SpeakerSegmentation => "speaker-segmentation",
            Self::SpeakerEmbedding => "speaker-embedding",
            Self::Omnilingual => "omnilingual",
            Self::Alignment => "alignment",
            Self::Canary => "canary",
            Self::OnnxNmt => "onnx-nmt",
        }
    }
}

impl std::fmt::Display for ModelCatalogModelType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for ModelCatalogModelType {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "zipformer" => Ok(Self::Zipformer),
            "sensevoice" => Ok(Self::Sensevoice),
            "paraformer" => Ok(Self::Paraformer),
            "punctuation" => Ok(Self::Punctuation),
            "vad" => Ok(Self::Vad),
            "itn" => Ok(Self::Itn),
            "whisper" => Ok(Self::Whisper),
            "funasr-nano" => Ok(Self::FunasrNano),
            "fire-red-asr" => Ok(Self::FireRedAsr),
            "fire-red-asr-ctc" => Ok(Self::FireRedAsrCtc),
            "dolphin" => Ok(Self::Dolphin),
            "qwen3-asr" => Ok(Self::Qwen3Asr),
            "parakeet-tdt" => Ok(Self::ParakeetTdt),
            "parakeet-unified" => Ok(Self::ParakeetUnified),
            "moonshine" => Ok(Self::Moonshine),
            "speaker-segmentation" => Ok(Self::SpeakerSegmentation),
            "speaker-embedding" => Ok(Self::SpeakerEmbedding),
            "omnilingual" => Ok(Self::Omnilingual),
            "alignment" => Ok(Self::Alignment),
            "canary" => Ok(Self::Canary),
            "onnx-nmt" => Ok(Self::OnnxNmt),
            _ => Err(format!("Unknown ModelCatalogModelType: {s}")),
        }
    }
}

impl TryFrom<&str> for ModelCatalogModelType {
    type Error = String;

    fn try_from(s: &str) -> Result<Self, Self::Error> {
        s.parse()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "kebab-case")]
pub enum ModelCatalogMode {
    Live,
    Streaming,
    Batch,
}

impl ModelCatalogMode {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Streaming => "streaming",
            Self::Batch => "batch",
        }
    }
}

impl std::fmt::Display for ModelCatalogMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for ModelCatalogMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "live" => Ok(Self::Live),
            "streaming" => Ok(Self::Streaming),
            "batch" => Ok(Self::Batch),
            _ => Err(format!("Unknown ModelCatalogMode: {s}")),
        }
    }
}

impl TryFrom<&str> for ModelCatalogMode {
    type Error = String;

    fn try_from(s: &str) -> Result<Self, Self::Error> {
        s.parse()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "kebab-case")]
pub enum ModelEngine {
    #[serde(rename = "sherpa-onnx")]
    SherpaOnnx,
    #[serde(rename = "llama-cpp")]
    LlamaCpp,
    #[serde(rename = "onnx-nmt")]
    OnnxNmt,
    #[serde(rename = "ort")]
    Ort,
}

impl ModelEngine {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::SherpaOnnx => "sherpa-onnx",
            Self::LlamaCpp => "llama-cpp",
            Self::OnnxNmt => "onnx-nmt",
            Self::Ort => "ort",
        }
    }
}

impl std::fmt::Display for ModelEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for ModelEngine {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "sherpa-onnx" => Ok(Self::SherpaOnnx),
            "llama-cpp" => Ok(Self::LlamaCpp),
            "onnx-nmt" => Ok(Self::OnnxNmt),
            "ort" => Ok(Self::Ort),
            _ => Err(format!("Unknown ModelEngine: {s}")),
        }
    }
}

impl TryFrom<&str> for ModelEngine {
    type Error = String;

    fn try_from(s: &str) -> Result<Self, Self::Error> {
        s.parse()
    }
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalogModel {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(rename = "type")]
    pub model_type: ModelCatalogModelType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modes: Option<Vec<ModelCatalogMode>>,
    /// All languages the model can recognize, sorted ascending ISO 639 codes
    /// (`yue` covers Cantonese). Empty for non-ASR models.
    pub languages: Vec<String>,
    pub language_mode: LanguageMode,
    pub size: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub artifacts: Vec<PresetModelArtifact>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_recommended: Option<bool>,
    pub is_archive: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    pub engine: ModelEngine,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ratings: Option<ModelRatings>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<ModelLabel>,
    pub rules: ModelRules,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version_label: Option<String>,
    pub install_path: String,
    pub download_path: String,
    pub is_installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interrupted_download: Option<crate::models::downloads::InterruptedDownloadInfo>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalogSection {
    #[serde(rename = "type")]
    pub section_type: ModelCatalogSectionType,
    pub groups: Vec<ModelCatalogGroup>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalogGroup {
    pub key: String,
    pub models: Vec<ModelCatalogModel>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "kebab-case")]
pub enum ModelCatalogSectionType {
    Asr,
    Punctuation,
    Vad,
    SpeakerSegmentation,
    SpeakerEmbedding,
    Alignment,
}

const MODEL_CATALOG_SECTION_TYPES: [ModelCatalogSectionType; 6] = [
    ModelCatalogSectionType::Asr,
    ModelCatalogSectionType::Punctuation,
    ModelCatalogSectionType::Vad,
    ModelCatalogSectionType::SpeakerSegmentation,
    ModelCatalogSectionType::SpeakerEmbedding,
    ModelCatalogSectionType::Alignment,
];

#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalogSelectionOptions {
    pub streaming: Vec<ModelSelectionOption>,
    pub batch: Vec<ModelSelectionOption>,
    pub speaker_segmentation: Vec<ModelSelectionOption>,
    pub speaker_embedding: Vec<ModelSelectionOption>,
    pub alignment: Vec<ModelSelectionOption>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct ModelSelectionOption {
    pub id: String,
    pub label: String,
    pub install_path: String,
    pub is_installed: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalogPathMatchToken {
    pub id: String,
    pub token: String,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub enum ModelDependencyConfigKey {
    VadModelPath,
    PunctuationModelPath,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct ModelDependencyRequest {
    pub model_id: String,
    pub config_key: ModelDependencyConfigKey,
    pub install_path: String,
    pub is_installed: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalogRestoreDefaults {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub streaming_model_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub batch_model_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vad_model_path: Option<String>,
    pub punctuation_model_path: Option<String>,
    pub speaker_segmentation_model_path: Option<String>,
    pub speaker_embedding_model_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alignment_model_path: Option<String>,
    pub enable_itn: bool,
    pub batch_vad_enabled: bool,
    pub vad_buffer_size: f64,
    pub max_concurrent: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct ModelSelectionPaths {
    pub streaming_model_path: String,
    pub batch_model_path: String,
    pub speaker_segmentation_model_path: String,
    pub speaker_embedding_model_path: String,
    #[serde(default)]
    pub alignment_model_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalogSelectedIds {
    pub streaming: Option<String>,
    pub batch: Option<String>,
    pub speaker_segmentation: Option<String>,
    pub speaker_embedding: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alignment: Option<String>,
}

/// Builds model metadata and settings-page grouping from an injected install-status set.
pub fn build_model_catalog_snapshot_with_installed_ids(
    models_dir: &Path,
    installed_model_ids: &HashSet<String>,
) -> ModelCatalogSnapshot {
    let models = preset_models()
        .iter()
        .map(|model| {
            ModelCatalogModel::from_preset(
                model,
                models_dir,
                installed_model_ids.contains(&model.id),
            )
        })
        .collect::<Vec<_>>();
    let sections = build_catalog_sections(&models);
    let selection_options = build_selection_options(&models);
    let model_path_by_id = build_model_path_by_id(&models);
    let model_id_by_normalized_path = build_model_id_by_normalized_path(&models);
    let path_match_tokens = build_path_match_tokens(&models);
    let dependency_requests_by_model_id = build_dependency_requests_by_model_id(&models);
    let restore_defaults = build_restore_defaults(&models);

    ModelCatalogSnapshot {
        models_dir: path_to_catalog_string(models_dir),
        models,
        sections,
        selection_options,
        model_path_by_id,
        model_id_by_normalized_path,
        path_match_tokens,
        dependency_requests_by_model_id,
        restore_defaults,
    }
}

pub fn resolve_model_catalog_selected_ids(
    snapshot: &ModelCatalogSnapshot,
    paths: &ModelSelectionPaths,
) -> ModelCatalogSelectedIds {
    ModelCatalogSelectedIds {
        streaming: resolve_selected_model_id(
            snapshot,
            &paths.streaming_model_path,
            &snapshot.selection_options.streaming,
        ),
        batch: resolve_selected_model_id(
            snapshot,
            &paths.batch_model_path,
            &snapshot.selection_options.batch,
        ),
        speaker_segmentation: resolve_selected_model_id(
            snapshot,
            &paths.speaker_segmentation_model_path,
            &snapshot.selection_options.speaker_segmentation,
        ),
        speaker_embedding: resolve_selected_model_id(
            snapshot,
            &paths.speaker_embedding_model_path,
            &snapshot.selection_options.speaker_embedding,
        ),
        alignment: paths.alignment_model_path.as_deref().and_then(|p| {
            resolve_selected_model_id(snapshot, p, &snapshot.selection_options.alignment)
        }),
    }
}

impl PresetModel {
    /// Resolves the installed model path under the given models directory.
    pub fn resolve_install_path(&self, models_dir: &Path) -> PathBuf {
        match &self.filename {
            Some(filename) => models_dir.join(filename),
            None => models_dir.join(&self.id),
        }
    }

    /// Returns the expected download filename under the given models directory.
    pub fn resolve_download_path(&self, models_dir: &Path) -> PathBuf {
        if self.is_archive() {
            models_dir.join(format!("{}.tar.bz2", self.id))
        } else {
            self.resolve_install_path(models_dir)
        }
    }

    /// Returns true when the preset ships as an archive.
    pub fn is_archive(&self) -> bool {
        self.is_archive.unwrap_or_else(|| {
            self.artifacts.first().is_some_and(|artifact| {
                artifact.filename.ends_with(".tar.bz2")
                    || artifact.filename.ends_with(".tar.gz")
                    || artifact.filename.ends_with(".zip")
            })
        })
    }

    /// Returns true when the preset is installed from multiple independently
    /// verified files into one model directory.
    pub fn is_multi_file(&self) -> bool {
        self.artifacts.len() > 1
    }

    /// Returns the single artifact backing archive and single-file presets.
    pub fn primary_artifact(&self) -> Option<&PresetModelArtifact> {
        self.artifacts.first()
    }

    /// Pure completeness rule for a resolved install path.
    ///
    /// Callers supply filesystem facts so Core stays free of I/O. Archive and
    /// multi-file directory presets are complete when any install path exists;
    /// single-file presets (including presets without an explicit `filename`
    /// that download to `models_dir/<id>`) require a non-empty regular file.
    pub fn install_path_is_complete(
        &self,
        path_exists: bool,
        is_file: bool,
        file_len: u64,
    ) -> bool {
        if !path_exists {
            return false;
        }
        if self.is_archive() || (self.is_multi_file() && self.filename.is_none()) {
            return true;
        }
        is_file && file_len > 0
    }

    /// Returns the effective rules for this preset model.
    pub fn resolved_rules(&self) -> ModelRules {
        self.rules.unwrap_or(DEFAULT_MODEL_RULES)
    }

    /// Returns true when the preset supports the requested mode.
    pub fn supports_mode(&self, mode: &str) -> bool {
        self.modes
            .as_ref()
            .map(|modes| {
                modes.iter().any(|item| {
                    item == mode
                        || (mode == "live" && item == "streaming")
                        || (mode == "streaming" && item == "live")
                })
            })
            .unwrap_or(false)
    }

    /// Returns true when the given ISO 639 language code is recognized by this
    /// model. `auto` is valid for every ASR model.
    pub fn supports_language(&self, code: &str) -> bool {
        if code.eq_ignore_ascii_case("auto") {
            return self.language_mode != LanguageMode::None;
        }
        self.languages
            .iter()
            .any(|item| item.eq_ignore_ascii_case(code))
    }

    /// Returns true when this preset model is an ASR model.
    pub fn is_asr(&self) -> bool {
        self.modes.as_ref().map(|m| !m.is_empty()).unwrap_or(false)
            && self.model_type != "punctuation"
            && self.model_type != "vad"
            && self.model_type != "speaker-segmentation"
            && self.model_type != "speaker-embedding"
            && self.model_type != "alignment"
            && self.model_type != "onnx-nmt"
    }

    /// Returns the human-readable selection label for this preset model.
    pub fn selection_label(&self) -> String {
        match &self.version_label {
            Some(version_label) => format!("{} · {}", self.name, version_label),
            None => self.name.clone(),
        }
    }
}

fn build_catalog_sections(models: &[ModelCatalogModel]) -> Vec<ModelCatalogSection> {
    MODEL_CATALOG_SECTION_TYPES
        .iter()
        .map(|section_type| {
            let mut group_indexes: HashMap<String, usize> = HashMap::new();
            let mut groups: Vec<ModelCatalogGroup> = Vec::new();

            for model in models
                .iter()
                .filter(|model| model_matches_section(model, *section_type))
            {
                let key = model.group_id.clone().unwrap_or_else(|| model.id.clone());

                if let Some(index) = group_indexes.get(&key).copied() {
                    groups[index].models.push(model.clone());
                } else {
                    group_indexes.insert(key.clone(), groups.len());
                    groups.push(ModelCatalogGroup {
                        key,
                        models: vec![model.clone()],
                    });
                }
            }

            ModelCatalogSection {
                section_type: *section_type,
                groups,
            }
        })
        .collect()
}

fn model_matches_section(model: &ModelCatalogModel, section_type: ModelCatalogSectionType) -> bool {
    match section_type {
        ModelCatalogSectionType::Punctuation => {
            model.model_type == ModelCatalogModelType::Punctuation
        }
        ModelCatalogSectionType::Vad => model.model_type == ModelCatalogModelType::Vad,
        ModelCatalogSectionType::SpeakerSegmentation => {
            model.model_type == ModelCatalogModelType::SpeakerSegmentation
        }
        ModelCatalogSectionType::SpeakerEmbedding => {
            model.model_type == ModelCatalogModelType::SpeakerEmbedding
        }
        ModelCatalogSectionType::Alignment => {
            model.model_type == ModelCatalogModelType::Alignment
                || model.model_type == ModelCatalogModelType::Omnilingual
        }
        ModelCatalogSectionType::Asr => !matches!(
            model.model_type,
            ModelCatalogModelType::Punctuation
                | ModelCatalogModelType::Vad
                | ModelCatalogModelType::SpeakerSegmentation
                | ModelCatalogModelType::SpeakerEmbedding
                | ModelCatalogModelType::Alignment
                | ModelCatalogModelType::OnnxNmt
        ),
    }
}

fn path_to_catalog_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn build_selection_options(models: &[ModelCatalogModel]) -> ModelCatalogSelectionOptions {
    ModelCatalogSelectionOptions {
        streaming: models
            .iter()
            .filter(|model| model.supports_mode("live") || model.supports_mode("streaming"))
            .map(ModelSelectionOption::from_catalog_model)
            .collect(),
        batch: models
            .iter()
            .filter(|model| model.supports_mode("batch"))
            .map(ModelSelectionOption::from_catalog_model)
            .collect(),
        speaker_segmentation: models
            .iter()
            .filter(|model| model.model_type == ModelCatalogModelType::SpeakerSegmentation)
            .map(ModelSelectionOption::from_catalog_model)
            .collect(),
        speaker_embedding: models
            .iter()
            .filter(|model| model.model_type == ModelCatalogModelType::SpeakerEmbedding)
            .map(ModelSelectionOption::from_catalog_model)
            .collect(),
        alignment: models
            .iter()
            .filter(|model| {
                model.model_type == ModelCatalogModelType::Alignment
                    || model.model_type == ModelCatalogModelType::Omnilingual
            })
            .map(ModelSelectionOption::from_catalog_model)
            .collect(),
    }
}

fn build_model_path_by_id(models: &[ModelCatalogModel]) -> HashMap<String, String> {
    models
        .iter()
        .map(|model| (model.id.clone(), model.install_path.clone()))
        .collect()
}

fn build_model_id_by_normalized_path(models: &[ModelCatalogModel]) -> HashMap<String, String> {
    models
        .iter()
        .map(|model| {
            (
                normalize_catalog_path(&model.install_path),
                model.id.clone(),
            )
        })
        .collect()
}

fn build_path_match_tokens(models: &[ModelCatalogModel]) -> Vec<ModelCatalogPathMatchToken> {
    models
        .iter()
        .map(|model| ModelCatalogPathMatchToken {
            id: model.id.clone(),
            token: normalize_catalog_path(model.filename.as_deref().unwrap_or(&model.id)),
        })
        .collect()
}

fn resolve_installed_companion_model<'a>(
    models_by_id: &HashMap<&str, &'a ModelCatalogModel>,
    preferred_ids: &[&str],
    model_type: ModelCatalogModelType,
) -> Option<&'a ModelCatalogModel> {
    for candidate_id in preferred_ids {
        if let Some(model) = models_by_id.get(candidate_id)
            && model.is_installed
        {
            return Some(*model);
        }
    }
    if model_type == ModelCatalogModelType::Punctuation {
        return None;
    }
    models_by_id
        .values()
        .copied()
        .filter(|model| model.model_type == model_type && model.is_installed)
        .min_by(|a, b| a.id.cmp(&b.id))
}

fn build_dependency_requests_by_model_id(
    models: &[ModelCatalogModel],
) -> HashMap<String, Vec<ModelDependencyRequest>> {
    let models_by_id = models
        .iter()
        .map(|model| (model.id.as_str(), model))
        .collect::<HashMap<_, _>>();
    let mut requests_by_model_id = HashMap::new();

    for model in models.iter().filter(|model| model.has_recognition_mode()) {
        let mut requests = Vec::new();
        if model.rules.requires_vad
            && let Some(request) = build_dependency_request(
                &models_by_id,
                DEFAULT_VAD_MODEL_ID,
                COMPATIBLE_VAD_MODEL_IDS,
                ModelCatalogModelType::Vad,
                ModelDependencyConfigKey::VadModelPath,
            )
        {
            requests.push(request);
        }
        if model.rules.requires_punctuation
            && let Some(request) = build_dependency_request(
                &models_by_id,
                DEFAULT_PUNCTUATION_MODEL_ID,
                COMPATIBLE_PUNCTUATION_MODEL_IDS,
                ModelCatalogModelType::Punctuation,
                ModelDependencyConfigKey::PunctuationModelPath,
            )
        {
            requests.push(request);
        }

        if !requests.is_empty() {
            requests_by_model_id.insert(model.id.clone(), requests);
        }
    }

    requests_by_model_id
}

fn build_dependency_request(
    models_by_id: &HashMap<&str, &ModelCatalogModel>,
    default_model_id: &str,
    compatible_ids: &[&str],
    model_type: ModelCatalogModelType,
    config_key: ModelDependencyConfigKey,
) -> Option<ModelDependencyRequest> {
    let model = resolve_installed_companion_model(models_by_id, compatible_ids, model_type)
        .or_else(|| models_by_id.get(default_model_id).copied())?;
    Some(ModelDependencyRequest {
        model_id: model.id.clone(),
        config_key,
        install_path: model.install_path.clone(),
        is_installed: model.is_installed,
    })
}

fn build_restore_defaults(models: &[ModelCatalogModel]) -> ModelCatalogRestoreDefaults {
    let models_by_id = models
        .iter()
        .map(|model| (model.id.as_str(), model))
        .collect::<HashMap<_, _>>();

    let fallback_asr_path = models_by_id
        .get(DEFAULT_SENSEVOICE_INT8_MODEL_ID)
        .filter(|model| model.is_installed)
        .or_else(|| {
            models_by_id
                .get(DEFAULT_SENSEVOICE_FP32_MODEL_ID)
                .filter(|model| model.is_installed)
        })
        .map(|model| model.install_path.clone());
    let vad_model_path = resolve_installed_companion_model(
        &models_by_id,
        COMPATIBLE_VAD_MODEL_IDS,
        ModelCatalogModelType::Vad,
    )
    .map(|model| model.install_path.clone());

    ModelCatalogRestoreDefaults {
        streaming_model_path: fallback_asr_path.clone(),
        batch_model_path: fallback_asr_path,
        vad_model_path,
        punctuation_model_path: Some(String::new()),
        speaker_segmentation_model_path: Some(String::new()),
        speaker_embedding_model_path: Some(String::new()),
        alignment_model_path: Some(String::new()),
        enable_itn: true,
        batch_vad_enabled: true,
        vad_buffer_size: 5.0,
        max_concurrent: 2,
    }
}

fn resolve_selected_model_id(
    snapshot: &ModelCatalogSnapshot,
    model_path: &str,
    options: &[ModelSelectionOption],
) -> Option<String> {
    if model_path.trim().is_empty() {
        return None;
    }

    let normalized_path = normalize_catalog_path(model_path);
    if let Some(model_id) = snapshot.model_id_by_normalized_path.get(&normalized_path)
        && options.iter().any(|option| option.id == *model_id)
    {
        return Some(model_id.clone());
    }

    for option in options {
        if let Some(token) = snapshot
            .path_match_tokens
            .iter()
            .find(|token| token.id == option.id)
            && !token.token.is_empty()
            && normalized_path.contains(&token.token)
        {
            return Some(option.id.clone());
        }
    }

    None
}

fn normalize_catalog_path(path: &str) -> String {
    path.replace('\\', "/").to_lowercase()
}

impl ModelCatalogModel {
    fn from_preset(model: &PresetModel, models_dir: &Path, is_installed: bool) -> Self {
        let install_path = model.resolve_install_path(models_dir);
        let download_path = model.resolve_download_path(models_dir);
        let model_type = model
            .model_type
            .parse::<ModelCatalogModelType>()
            .unwrap_or_else(|_| {
                panic!(
                    "Unknown model type '{}' in preset model '{}'",
                    model.model_type, model.id
                )
            });
        let modes = model.modes.as_ref().map(|modes| {
            modes
                .iter()
                .map(|mode| {
                    mode.parse::<ModelCatalogMode>().unwrap_or_else(|_| {
                        panic!(
                            "Unknown model mode '{}' in preset model '{}'",
                            mode, model.id
                        )
                    })
                })
                .collect()
        });
        let engine = model
            .engine
            .as_deref()
            .unwrap_or("sherpa-onnx")
            .parse::<ModelEngine>()
            .unwrap_or_else(|_| panic!("Unknown model engine in preset model '{}'", model.id));

        let interrupted_download = if !is_installed {
            crate::models::downloads::inspect_interrupted_download(models_dir, &model.id)
        } else {
            None
        };

        Self {
            id: model.id.clone(),
            name: model.name.clone(),
            description: model.description.clone(),
            model_type,
            modes,
            languages: model.languages.clone(),
            language_mode: model.language_mode,
            size: model.size.clone(),
            is_recommended: model.is_recommended,
            is_archive: model.is_archive(),
            artifacts: model.artifacts.clone(),
            filename: model.filename.clone(),
            engine,
            ratings: model.ratings,
            labels: model.labels.clone(),
            rules: model.resolved_rules(),
            group_id: model.group_id.clone(),
            version_label: model.version_label.clone(),
            install_path: path_to_catalog_string(&install_path),
            download_path: path_to_catalog_string(&download_path),
            is_installed,
            interrupted_download,
        }
    }

    pub fn supports_mode(&self, mode: &str) -> bool {
        self.modes
            .as_ref()
            .map(|modes| {
                modes.iter().any(|item| {
                    item.as_str() == mode
                        || (mode == "live" && item == &ModelCatalogMode::Streaming)
                        || (mode == "streaming" && item == &ModelCatalogMode::Live)
                })
            })
            .unwrap_or(false)
    }

    pub fn has_recognition_mode(&self) -> bool {
        self.modes
            .as_ref()
            .map(|modes| !modes.is_empty())
            .unwrap_or(false)
    }

    /// Returns true when this catalog model is an ASR model.
    pub fn is_asr(&self) -> bool {
        self.modes.as_ref().map(|m| !m.is_empty()).unwrap_or(false)
            && !matches!(
                self.model_type,
                ModelCatalogModelType::Punctuation
                    | ModelCatalogModelType::Vad
                    | ModelCatalogModelType::SpeakerSegmentation
                    | ModelCatalogModelType::SpeakerEmbedding
                    | ModelCatalogModelType::Alignment
                    | ModelCatalogModelType::OnnxNmt
            )
    }

    /// Returns the human-readable selection label for this catalog model.
    pub fn selection_label(&self) -> String {
        model_selection_label(self)
    }
}

impl ModelSelectionOption {
    fn from_catalog_model(model: &ModelCatalogModel) -> Self {
        Self {
            id: model.id.clone(),
            label: model_selection_label(model),
            install_path: model.install_path.clone(),
            is_installed: model.is_installed,
        }
    }
}

fn model_selection_label(model: &ModelCatalogModel) -> String {
    match &model.version_label {
        Some(version_label) => format!("{} · {}", model.name, version_label),
        None => model.name.clone(),
    }
}
