use sona_core::transcription::speaker_review::{
    SpeakerReviewFilter, SpeakerReviewSnapshot, SpeakerReviewStatus,
};

#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum FfiSpeakerFilterV1 {
    Pending,
    Suggested,
    Anonymous,
    Identified,
    Reviewed,
    All,
}
impl From<FfiSpeakerFilterV1> for SpeakerReviewFilter {
    fn from(value: FfiSpeakerFilterV1) -> Self {
        match value {
            FfiSpeakerFilterV1::Pending => Self::Pending,
            FfiSpeakerFilterV1::Suggested => Self::Suggested,
            FfiSpeakerFilterV1::Anonymous => Self::Anonymous,
            FfiSpeakerFilterV1::Identified => Self::Identified,
            FfiSpeakerFilterV1::Reviewed => Self::Reviewed,
            FfiSpeakerFilterV1::All => Self::All,
        }
    }
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum FfiSpeakerChangeV1 {
    Confirm {
        group_id: String,
    },
    Reset {
        group_id: String,
    },
    AssignProfile {
        group_id: String,
        profile_id: String,
    },
    LabelGroup {
        group_id: String,
        label: String,
    },
    NewGroup {
        segment_id: String,
        label: String,
    },
    JoinGroup {
        segment_id: String,
        group_id: String,
    },
    AssignSegmentProfile {
        segment_id: String,
        profile_id: String,
    },
    Clear {
        segment_id: String,
    },
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiSpeakerProfileChoiceV1 {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct FfiSpeakerProfileSampleV1 {
    pub id: String,
    pub file_path: String,
    pub source_name: String,
    pub duration_seconds: f32,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct FfiSpeakerProfileV1 {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub scope: String,
    pub project_ids: Vec<String>,
    pub samples: Vec<FfiSpeakerProfileSampleV1>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiSpeakerPreviewV1 {
    pub id: String,
    pub text: String,
    pub start: f64,
    pub display_start: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiSpeakerSuggestionV1 {
    pub profile_id: String,
    pub name: String,
    pub display_score: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiSpeakerGroupV1 {
    pub id: String,
    pub label: String,
    pub anonymous_label: String,
    pub state: String,
    pub reviewed: bool,
    pub pending: bool,
    pub count: u64,
    pub duration: String,
    pub previews: Vec<FfiSpeakerPreviewV1>,
    pub suggestions: Vec<FfiSpeakerSuggestionV1>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct FfiSpeakerReviewV1 {
    pub groups: Vec<FfiSpeakerGroupV1>,
    pub total: u64,
    pub pending: u64,
    pub suggested: u64,
    pub anonymous: u64,
    pub identified: u64,
    pub reviewed: u64,
}

impl From<SpeakerReviewSnapshot> for FfiSpeakerReviewV1 {
    fn from(value: SpeakerReviewSnapshot) -> Self {
        let counts = value.counts;
        Self {
            total: counts.total as u64,
            pending: counts.pending as u64,
            suggested: counts.suggested as u64,
            anonymous: counts.anonymous as u64,
            identified: counts.identified as u64,
            reviewed: counts.reviewed as u64,
            groups: value
                .visible_groups
                .into_iter()
                .map(|group| FfiSpeakerGroupV1 {
                    id: group.group_id,
                    label: group.display_label,
                    anonymous_label: group.anonymous_label,
                    state: group.state,
                    reviewed: group.review_status == SpeakerReviewStatus::Reviewed,
                    pending: group.review_status == SpeakerReviewStatus::Pending,
                    count: group.segment_count as u64,
                    duration: group.display_duration,
                    previews: group
                        .preview_segments
                        .into_iter()
                        .map(|p| FfiSpeakerPreviewV1 {
                            id: p.id,
                            text: p.text,
                            start: p.start,
                            display_start: p.display_start,
                        })
                        .collect(),
                    suggestions: group
                        .candidates
                        .into_iter()
                        .map(|c| FfiSpeakerSuggestionV1 {
                            profile_id: c.profile_id,
                            name: c.profile_name,
                            display_score: c.display_score,
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}
