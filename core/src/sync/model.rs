use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::SyncError;

pub const SYNC_PROTOCOL_VERSION: u64 = 4;
pub const SYNC_LEGACY_PROTOCOL_VERSION_V3: u64 = 3;
pub const MAX_SYNC_CLOCK_SKEW_MS: u64 = 15 * 60 * 1_000;
pub const MAX_HLC_FUTURE_DRIFT_MS: u64 = 60 * 60 * 1_000;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SyncPresetV1 {
    Content,
    #[default]
    Standard,
    Full,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct SyncCredentialScopes {
    pub llm_providers: bool,
    pub asr_providers: bool,
    pub media_servers: bool,
    pub http_api_server: bool,
}

impl Default for SyncCredentialScopes {
    fn default() -> Self {
        Self {
            llm_providers: true,
            asr_providers: true,
            media_servers: false,
            http_api_server: false,
        }
    }
}

impl SyncCredentialScopes {
    pub fn none() -> Self {
        Self {
            llm_providers: false,
            asr_providers: false,
            media_servers: false,
            http_api_server: false,
        }
    }

    pub fn all() -> Self {
        Self {
            llm_providers: true,
            asr_providers: true,
            media_servers: true,
            http_api_server: true,
        }
    }

    pub fn any_enabled(&self) -> bool {
        self.llm_providers || self.asr_providers || self.media_servers || self.http_api_server
    }

    pub fn allows_category(&self, category: CredentialCategory) -> bool {
        match category {
            CredentialCategory::LlmProvider | CredentialCategory::LlmModel => self.llm_providers,
            CredentialCategory::AsrOnline
            | CredentialCategory::AsrBatch
            | CredentialCategory::AsrStreaming => self.asr_providers,
            CredentialCategory::MediaServer => self.media_servers,
            CredentialCategory::HttpApiServer => self.http_api_server,
        }
    }

    pub fn allows_entity_id(&self, entity_id: &str) -> bool {
        if let Some(category) = CredentialCategory::from_entity_id(entity_id) {
            self.allows_category(category)
        } else {
            false
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default, rename_all = "camelCase")]
pub struct SyncScopeConfig {
    pub projects_and_history: bool,
    pub vocabularies: bool,
    pub templates_and_prompts: bool,
    pub speaker_profiles: bool,
    pub general_settings: bool,
    pub ai_and_asr_configs: bool,
    pub sync_active_engine_selections: bool,
    pub automation_rules: bool,
    pub media_servers: bool,
    pub credentials: SyncCredentialScopes,
}

impl Default for SyncScopeConfig {
    fn default() -> Self {
        Self::from_preset(SyncPresetV1::Standard)
    }
}

impl SyncScopeConfig {
    pub fn from_preset(preset: SyncPresetV1) -> Self {
        match preset {
            SyncPresetV1::Content => Self {
                projects_and_history: true,
                vocabularies: false,
                templates_and_prompts: false,
                speaker_profiles: false,
                general_settings: false,
                ai_and_asr_configs: false,
                sync_active_engine_selections: false,
                automation_rules: false,
                media_servers: false,
                credentials: SyncCredentialScopes::none(),
            },
            SyncPresetV1::Standard => Self {
                projects_and_history: true,
                vocabularies: true,
                templates_and_prompts: true,
                speaker_profiles: true,
                general_settings: false,
                ai_and_asr_configs: true,
                sync_active_engine_selections: false,
                automation_rules: false,
                media_servers: false,
                credentials: SyncCredentialScopes::default(),
            },
            SyncPresetV1::Full => Self {
                projects_and_history: true,
                vocabularies: true,
                templates_and_prompts: true,
                speaker_profiles: true,
                general_settings: false,
                ai_and_asr_configs: true,
                sync_active_engine_selections: false,
                automation_rules: true,
                media_servers: true,
                credentials: SyncCredentialScopes::all(),
            },
        }
    }

    pub fn matched_preset(&self) -> Option<SyncPresetV1> {
        let normalized = self.normalized_for_preset_match();
        if normalized == Self::from_preset(SyncPresetV1::Content) {
            Some(SyncPresetV1::Content)
        } else if normalized == Self::from_preset(SyncPresetV1::Standard) {
            Some(SyncPresetV1::Standard)
        } else if normalized == Self::from_preset(SyncPresetV1::Full) {
            Some(SyncPresetV1::Full)
        } else {
            None
        }
    }

    fn normalized_for_preset_match(self) -> Self {
        Self {
            general_settings: false,
            sync_active_engine_selections: false,
            ..self
        }
    }

    pub fn allows_entity_kind(&self, kind: SyncEntityKind) -> bool {
        match kind {
            SyncEntityKind::Project
            | SyncEntityKind::HistoryItem
            | SyncEntityKind::HistoryTranscript
            | SyncEntityKind::TranscriptSegment
            | SyncEntityKind::HistorySummary
            | SyncEntityKind::TranscriptSnapshot => self.projects_and_history,
            SyncEntityKind::VocabularySet | SyncEntityKind::VocabularyRule => self.vocabularies,
            SyncEntityKind::SummaryTemplate | SyncEntityKind::PolishPreset => {
                self.templates_and_prompts
            }
            SyncEntityKind::SpeakerProfile => self.speaker_profiles,
            SyncEntityKind::Setting => {
                self.vocabularies
                    || self.templates_and_prompts
                    || self.ai_and_asr_configs
                    || self.media_servers
            }
            SyncEntityKind::AutomationProfile | SyncEntityKind::AutomationRule => {
                self.automation_rules
            }
            SyncEntityKind::CredentialProfile => self.credentials.any_enabled(),
        }
    }

    pub fn allows_setting_key(&self, key: &str) -> bool {
        if let Some(entry) = crate::config::registry::find_portable_entry_by_key(key) {
            return entry.scope_gate.allows(self);
        }
        if crate::config::registry::is_legacy_envelope_setting_key(key) {
            return self.ai_and_asr_configs;
        }
        false
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum CredentialCategory {
    LlmProvider,
    LlmModel,
    AsrOnline,
    AsrBatch,
    AsrStreaming,
    MediaServer,
    HttpApiServer,
}

impl CredentialCategory {
    pub fn entity_prefix(self) -> &'static str {
        match self {
            Self::LlmProvider => "llm_provider::",
            Self::LlmModel => "llm_model::",
            Self::AsrOnline => "asr_online::",
            Self::AsrBatch => "asr_batch::",
            Self::AsrStreaming => "asr_streaming::",
            Self::MediaServer => "media_server::",
            Self::HttpApiServer => "http_api_server::",
        }
    }

    pub fn entity_id(self, target_id: &str) -> String {
        format!("{}{target_id}", self.entity_prefix())
    }

    pub fn from_entity_id(entity_id: &str) -> Option<Self> {
        if entity_id.starts_with("llm_provider::") {
            Some(Self::LlmProvider)
        } else if entity_id.starts_with("llm_model::") {
            Some(Self::LlmModel)
        } else if entity_id.starts_with("asr_online::") {
            Some(Self::AsrOnline)
        } else if entity_id.starts_with("asr_batch::") {
            Some(Self::AsrBatch)
        } else if entity_id.starts_with("asr_streaming::") {
            Some(Self::AsrStreaming)
        } else if entity_id.starts_with("media_server::") {
            Some(Self::MediaServer)
        } else if entity_id.starts_with("http_api_server::") {
            Some(Self::HttpApiServer)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SyncedCredentialPayload {
    pub category: CredentialCategory,
    pub target_id: String,
    pub fields: BTreeMap<String, String>,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub updated_at_ms: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SyncLifecycleState {
    Disabled,
    Locked,
    Idle,
    Syncing,
    Paused,
    Error,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SyncErrorSnapshot {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SyncStatusSnapshot {
    pub state: SyncLifecycleState,
    pub provider_id: Option<String>,
    pub vault_id: Option<String>,
    pub preset: Option<SyncPresetV1>,
    #[serde(default)]
    pub scope: Option<SyncScopeConfig>,
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub last_success_at_ms: Option<u64>,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub pending_operation_count: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub conflict_count: u64,
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub next_retry_at_ms: Option<u64>,
    pub last_error: Option<SyncErrorSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub protocol_version: Option<u64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub upgrade_available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub recommended_poll_interval_ms: Option<u64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SyncRunResult {
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub pulled_segment_count: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub pulled_checkpoint_count: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub pushed_segment_count: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub applied_operation_count: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub published_operation_count: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub conflict_count: u64,
    pub checkpoint_published: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SyncJoinPreview {
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub local_operation_count: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub remote_operation_count: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub projected_conflict_count: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SyncProviderDescriptor {
    pub id: String,
    pub display_name: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SyncConflictResolution {
    KeepCurrent,
    UseConflicting,
    KeepBoth,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub struct HybridLogicalClock {
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub physical_ms: u64,
    pub logical: u32,
}

impl HybridLogicalClock {
    pub fn tick(self, now_ms: u64) -> Self {
        if now_ms > self.physical_ms {
            Self {
                physical_ms: now_ms,
                logical: 0,
            }
        } else {
            Self {
                physical_ms: self.physical_ms,
                logical: self.logical.saturating_add(1),
            }
        }
    }

    pub fn observe(self, remote: Self, now_ms: u64) -> Self {
        let physical_ms = self.physical_ms.max(remote.physical_ms).max(now_ms);
        let logical = match (
            physical_ms == self.physical_ms,
            physical_ms == remote.physical_ms,
        ) {
            (true, true) => self.logical.max(remote.logical).saturating_add(1),
            (true, false) => self.logical.saturating_add(1),
            (false, true) => remote.logical.saturating_add(1),
            (false, false) => 0,
        };
        Self {
            physical_ms,
            logical,
        }
    }

    pub fn observe_bounded(
        self,
        remote: Self,
        local_now_ms: u64,
        max_future_drift_ms: u64,
    ) -> (Self, bool) {
        let max_allowed = local_now_ms.saturating_add(max_future_drift_ms);
        if remote.physical_ms > max_allowed {
            let clamped_remote = Self {
                physical_ms: max_allowed,
                logical: 0,
            };
            (self.observe(clamped_remote, local_now_ms), true)
        } else {
            (self.observe(remote, local_now_ms), false)
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SyncVersion {
    pub clock: HybridLogicalClock,
    pub device_id: String,
    pub operation_id: String,
}

impl Ord for SyncVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        self.clock
            .cmp(&other.clock)
            .then_with(|| self.device_id.cmp(&other.device_id))
            .then_with(|| self.operation_id.cmp(&other.operation_id))
    }
}

impl PartialOrd for SyncVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SyncCausalContext {
    #[cfg_attr(
        feature = "specta",
        specta(type = BTreeMap<String, specta_typescript::Number>)
    )]
    pub observed_sequences: BTreeMap<String, u64>,
}

impl SyncCausalContext {
    pub fn observes(&self, device_id: &str, sequence: u64) -> bool {
        self.observed_sequences
            .get(device_id)
            .is_some_and(|observed| *observed >= sequence)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SyncEntityKind {
    Project,
    HistoryItem,
    HistoryTranscript,
    TranscriptSegment,
    HistorySummary,
    TranscriptSnapshot,
    Setting,
    SummaryTemplate,
    PolishPreset,
    VocabularySet,
    VocabularyRule,
    SpeakerProfile,
    AutomationProfile,
    AutomationRule,
    CredentialProfile,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SyncEntityKey {
    pub kind: SyncEntityKind,
    pub id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SyncOperationKind {
    SetField {
        field: String,
        #[cfg_attr(feature = "specta", specta(type = specta_typescript::Unknown))]
        value: Value,
    },
    DeleteEntity,
}

impl SyncOperationKind {
    pub fn field(&self) -> Option<&str> {
        match self {
            Self::SetField { field, .. } => Some(field),
            Self::DeleteEntity => None,
        }
    }

    pub fn has_same_value(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::SetField {
                    field: left_field,
                    value: left_value,
                },
                Self::SetField {
                    field: right_field,
                    value: right_value,
                },
            ) => left_field == right_field && left_value == right_value,
            (Self::DeleteEntity, Self::DeleteEntity) => true,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SyncOperation {
    pub operation_id: String,
    pub source_device_id: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub source_sequence: u64,
    pub causal_context: SyncCausalContext,
    pub version: SyncVersion,
    pub entity: SyncEntityKey,
    pub kind: SyncOperationKind,
}

/// Stable replay order: apply parent entities and setting dependencies first.
/// Operations with the same rank must retain their original wire order.
impl SyncEntityKey {
    pub fn replay_rank(&self) -> (u8, u8) {
        (
            entity_dependency_rank(self.kind),
            setting_dependency_rank(self.kind, &self.id),
        )
    }
}

pub fn entity_dependency_rank(kind: SyncEntityKind) -> u8 {
    match kind {
        SyncEntityKind::Project
        | SyncEntityKind::SummaryTemplate
        | SyncEntityKind::PolishPreset
        | SyncEntityKind::VocabularySet
        | SyncEntityKind::SpeakerProfile
        | SyncEntityKind::Setting
        | SyncEntityKind::CredentialProfile
        | SyncEntityKind::AutomationProfile => 0,
        SyncEntityKind::HistoryItem
        | SyncEntityKind::VocabularyRule
        | SyncEntityKind::AutomationRule => 1,
        SyncEntityKind::HistoryTranscript
        | SyncEntityKind::HistorySummary
        | SyncEntityKind::TranscriptSnapshot => 2,
        SyncEntityKind::TranscriptSegment => 3,
    }
}

pub fn setting_dependency_rank(kind: SyncEntityKind, id: &str) -> u8 {
    if kind != SyncEntityKind::Setting {
        return 0;
    }
    match id {
        "app-config::mediaServers" => 0,
        "app-config::activeMediaServerId" => 2,
        _ => 1,
    }
}

impl SyncOperation {
    pub fn observes(&self, other: &Self) -> bool {
        if self.source_device_id == other.source_device_id {
            self.source_sequence > other.source_sequence
                || (self.source_sequence == other.source_sequence && self.version > other.version)
        } else {
            self.causal_context
                .observes(&other.source_device_id, other.source_sequence)
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SyncConflictKind {
    ConcurrentWrite,
    DeleteVsWrite,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SyncConflict {
    pub kind: SyncConflictKind,
    pub winner: SyncOperation,
    pub loser: SyncOperation,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entity_snapshot: Vec<SyncOperation>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SyncDevicePlatform {
    DesktopWindows,
    DesktopMacos,
    DesktopLinux,
    Android,
    Cli,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SyncDeviceRecord {
    pub device_id: String,
    pub display_name: String,
    pub platform: SyncDevicePlatform,
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    pub last_synced_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    pub is_current_device: bool,
    #[cfg_attr(
        feature = "specta",
        specta(type = Option<specta_typescript::Number>)
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_at_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SyncActivityTrigger {
    #[default]
    Manual,
    Auto,
    LocalChange,
    Foreground,
    InitialJoin,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SyncActivityOutcome {
    #[default]
    Success,
    Partial,
    Error,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SyncActivityEntry {
    pub id: String,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub timestamp_ms: u64,
    pub trigger: SyncActivityTrigger,
    pub outcome: SyncActivityOutcome,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub pulled_count: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub pushed_count: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub applied_count: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub published_count: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub conflict_count: u64,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub duration_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SyncConflictSummary {
    pub conflict_id: String,
    pub kind: SyncConflictKind,
    pub entity: SyncEntityKey,
    pub field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_title: Option<String>,
    #[cfg_attr(feature = "specta", specta(type = specta_typescript::Number))]
    pub created_at_ms: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SyncConflictDetail {
    pub summary: SyncConflictSummary,
    pub current: SyncOperation,
    pub conflicting: SyncOperation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_device_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflicting_device_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SyncMergeOutcome {
    pub winner: SyncOperation,
    pub conflict: Option<SyncConflict>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(transparent)]
pub struct SyncObjectKey(String);

impl SyncObjectKey {
    pub fn parse(value: impl Into<String>) -> Result<Self, SyncError> {
        let value = value.into();
        if value.is_empty()
            || value.starts_with('/')
            || value.ends_with('/')
            || value.contains('\\')
            || value.contains(':')
        {
            return Err(SyncError::InvalidObjectKey(value));
        }
        if value
            .split('/')
            .any(|segment| segment.is_empty() || segment == "." || segment == "..")
        {
            return Err(SyncError::InvalidObjectKey(value));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for SyncObjectKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(transparent)]
pub struct SyncObjectPrefix(String);

impl SyncObjectPrefix {
    pub fn root() -> Self {
        Self(String::new())
    }

    pub fn parse(value: impl Into<String>) -> Result<Self, SyncError> {
        let value = value.into();
        if value.is_empty() {
            return Ok(Self::root());
        }
        SyncObjectKey::parse(value.clone())?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&SyncObjectKey> for SyncObjectPrefix {
    fn from(key: &SyncObjectKey) -> Self {
        Self(key.as_str().to_string())
    }
}

pub const SPEAKER_PROFILE_SAMPLE_FIELD_PREFIX: &str = "sample::";
pub const MAX_SYNC_SPEAKER_SAMPLE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncedSpeakerSamplePayload {
    pub source_name: String,
    pub duration_seconds: f64,
    pub sort_order: u32,
    pub content_hash: String,
    pub byte_size: u64,
}

pub fn speaker_sample_field(sample_id: &str) -> String {
    format!("{SPEAKER_PROFILE_SAMPLE_FIELD_PREFIX}{sample_id}")
}

pub fn parse_speaker_sample_field(field: &str) -> Option<&str> {
    field
        .strip_prefix(SPEAKER_PROFILE_SAMPLE_FIELD_PREFIX)
        .filter(|id| !id.is_empty())
}

pub fn is_safe_speaker_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

pub fn is_valid_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
