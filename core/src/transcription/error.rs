use thiserror::Error;

#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum TranscriptPostprocessError {
    #[error("{reason}")]
    RuleCompilation { pattern: String, reason: String },
}

#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum SpeakerCorrectionError {
    #[error("Speaker correction requires a source speaker id.")]
    MissingGroupId,
    #[error("Speaker correction requires an existing speaker group.")]
    UnknownGroup,
    #[error("Speaker correction requires a unique segment.")]
    InvalidSegment,
    #[error("Speaker label must be a non-empty single line of at most 100 characters.")]
    InvalidLabel,
    #[error("Speaker profile not found: {profile_id}")]
    ProfileNotFound { profile_id: String },
}
