use serde::{Deserialize, Serialize};
#[cfg(feature = "specta")]
use specta::Type;

/// Policy governing downloads (model artifacts, CUDA addons, app update packages)
/// when the active OS network connection is detected as metered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "lowercase")]
pub enum MeteredDownloadPolicy {
    Allow,
    #[default]
    Ask,
    Block,
}

impl MeteredDownloadPolicy {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Ask => "ask",
            Self::Block => "block",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "allow" => Self::Allow,
            "block" => Self::Block,
            _ => Self::Ask,
        }
    }
}
