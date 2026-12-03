use serde::{Deserialize, Serialize};
#[cfg(feature = "specta")]
use specta::Type;

/// Outcome of evaluating [`MeteredDownloadPolicy`] for a download request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeteredDownloadDecision {
    Allow,
    Confirm,
    Block,
}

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

    /// Evaluates whether a download may proceed given metered connection state
    /// and an explicit caller override (`allow_metered`).
    #[must_use]
    pub fn evaluate(self, is_metered: bool, allow_metered: bool) -> MeteredDownloadDecision {
        if !is_metered {
            return MeteredDownloadDecision::Allow;
        }
        match self {
            Self::Allow => MeteredDownloadDecision::Allow,
            Self::Ask if allow_metered => MeteredDownloadDecision::Allow,
            Self::Ask => MeteredDownloadDecision::Confirm,
            Self::Block => MeteredDownloadDecision::Block,
        }
    }
}
