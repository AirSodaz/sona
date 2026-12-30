/**
 * Sub-config interfaces for AppConfig.
 *
 * AppConfig is split into domain-specific slices so that consumers
 * can subscribe only to the fields they care about, reducing
 * unnecessary re-renders.
 */

import type {
  AppConfig as GeneratedAppConfig,
  AppFont_Serialize as GeneratedAppFont,
  AppLanguagePreference as GeneratedAppLanguagePreference,
  AppLogLevel as GeneratedAppLogLevel,
} from '../bindings';
import type { EmbyToolOverrides } from './emby';
import type { LlmSettings, SummaryCustomTemplate, SummaryTemplateId } from './llm';
import type { MediaServerProfile } from './mediaServer';
import type { SpeakerProfile } from './speaker';

// ---------------------------------------------------------------------------
// UI preferences
// ---------------------------------------------------------------------------

/** Supported desktop UI/body font preset. */
export type AppFont = GeneratedAppFont;

/** Supported minimum log levels, from most verbose to least verbose. */
export type AppLogLevel = GeneratedAppLogLevel;

/** Saved UI language preference. */
export type AppLanguagePreference = GeneratedAppLanguagePreference;

/** Resolved UI language loaded by i18next. */
export type ResolvedAppLanguage = Exclude<AppLanguagePreference, 'auto'>;

/** Application theme preference as stored in config. */
export type AppThemePreference = 'auto' | 'light' | 'dark';

/**
 * Concrete theme after `auto` has been matched against the OS color scheme.
 *
 * This is what gets applied to the DOM and pushed to the native window frame,
 * both of which need a definite value rather than a preference.
 */
export type ResolvedAppTheme = Exclude<AppThemePreference, 'auto'>;

/** Application-level UI preferences. */
export interface UIConfig {
  /** Application UI language preference. */
  appLanguage: AppLanguagePreference;
  /** Application theme preference. */
  theme?: AppThemePreference;
  /** Font preference. */
  font?: AppFont;
  /** Whether to minimize to tray on exit. Default: true. */
  minimizeToTrayOnExit?: boolean;
  /** Whether to launch the application on system startup. Default: false. */
  autoStart?: boolean;
  /** Whether to start silently minimized to tray when auto-launched. Default: false. */
  silentStart?: boolean;
  /** Whether to automatically check for updates on startup. */
  autoCheckUpdates?: boolean;
  /** Whether to automatically download updates when found by auto-check. Default: true. */
  autoDownloadUpdates?: boolean;
  /** Legacy UI gate kept for migration compatibility. */
  enableCloudSync?: boolean;
  /** Whether background automatic cloud sync is enabled. Default: true. */
  syncAutoEnabled?: boolean;
  /** Periodic background sync interval in minutes. Default: 5. */
  syncIntervalMinutes?: number;
  /** Header sync status pill display mode. Default: 'always'. */
  syncHeaderPillMode?: 'always' | 'errors_only' | 'hidden';
  /** Minimum log level for frontend and native application logs. Default: 'info'. */
  logLevel?: AppLogLevel;
  /** Workspace view mode. Default: 'list' */
  projectsViewMode?: 'list' | 'grid' | 'table';
}

// ---------------------------------------------------------------------------
// Shortcuts
// ---------------------------------------------------------------------------

/** Customizable keyboard shortcuts. */
export interface ShortcutConfig {
  /** Shortcut to start/stop live recording. Default: 'Ctrl + Space'. */
  liveRecordShortcut?: string;
}

// ---------------------------------------------------------------------------
// Audio / input devices
// ---------------------------------------------------------------------------

/** Audio input device settings. */
export interface AudioConfig {
  /** ID of the selected microphone device. Default: 'default'. */
  microphoneId?: string;
  /** Microphone boost factor (1.0 to 5.0). Default: 1.0. */
  microphoneBoost?: number;
  /** ID of the selected system audio device. Default: 'default'. */
  systemAudioDeviceId?: string;
  /** Whether to mute system audio during recording. Default: false. */
  muteDuringRecording?: boolean;
  /** Whether to keep microphone capture warm when voice typing is idle. Default: false. */
  keepMicrophoneActive?: boolean;
  /** Whether FFmpeg extension is enabled for fallback and extended formats. Default: false. */
  ffmpegEnabled?: boolean;
  /** Custom FFmpeg executable path. Default: '' (bundled sidecar). */
  ffmpegPath?: string;
}

// ---------------------------------------------------------------------------
// Local model paths and management
// ---------------------------------------------------------------------------

export type AsrEngine = 'local' | 'online';
export type AsrMode = 'streaming' | 'batch';
export type AsrSelectionSlot = 'live' | 'caption' | 'voiceTyping' | 'batch';
export type OnlineAsrProviderId = string;

export interface AsrModelSelection {
  engine: AsrEngine;
  mode: AsrMode;
  modelId?: string | null;
  modelPath: string;
  providerId?: string | null;
  profileId?: string | null;
}

export type OnlineAsrProviderConfig = Record<string, unknown>;

export interface AsrProviderConfig {
  online?: Record<string, OnlineAsrProviderConfig>;
  /** @deprecated Older config snapshots stored Volcengine directly here. */
  volcengineDoubao?: OnlineAsrProviderConfig;
  /** @deprecated Used for migration if needed. */
  groqWhisper?: OnlineAsrProviderConfig;
}

export interface AsrConfig {
  selections: Record<AsrSelectionSlot, AsrModelSelection>;
  providers?: AsrProviderConfig;
}

/**
 * Scenario scope for per-scenario model settings.
 *
 * - `live`: real-time recording (also followed by caption & voice typing).
 * - `batch`: batch file import.
 */
export type AsrScenario = 'live' | 'batch';

/** Model paths and related management settings. */
export interface ModelConfig {
  /** ASR engine/profile selections. */
  asr?: AsrConfig;
  /** Path to streaming model (e.g. sherpa-onnx streaming sensevoice). */
  streamingModelPath: string;
  /** Path to batch model (e.g. sherpa-onnx batch sensevoice). */
  batchModelPath: string;
  /** Path to punctuation model used by live recording. */
  livePunctuationModelPath?: string;
  /** Path to VAD model used by live recording. */
  liveVadModelPath?: string;
  /** Path to the speaker segmentation model used by live recording. */
  liveSpeakerSegmentationModelPath?: string;
  /** Path to the speaker embedding model used by live recording. */
  liveSpeakerEmbeddingModelPath?: string;
  /** Path to the CTC alignment model used by live recording. */
  liveAlignmentModelPath?: string;
  /** Whether live speaker diarization is enabled. */
  liveSpeakerDiarizationEnabled?: boolean;
  /** Path to punctuation model used by batch import. */
  batchPunctuationModelPath?: string;
  /** Path to VAD model used by batch import. */
  batchVadModelPath?: string;
  /** Path to the speaker segmentation model used by batch import. */
  batchSpeakerSegmentationModelPath?: string;
  /** Path to the speaker embedding model used by batch import. */
  batchSpeakerEmbeddingModelPath?: string;
  /** Path to the CTC alignment model used by batch import. */
  batchAlignmentModelPath?: string;
  /** Whether batch speaker diarization is enabled. */
  batchSpeakerDiarizationEnabled?: boolean;
  /** Speaker diarization and recognition sensitivity: 'permissive' | 'balanced' | 'strict'. */
  speakerDiarizationSensitivity?: 'permissive' | 'balanced' | 'strict';
  /** @deprecated Migrated to githubMirror / huggingfaceMirror in configVersion 10. */
  modelDownloadMirror?: string;
}

// ---------------------------------------------------------------------------
// Network & download settings
// ---------------------------------------------------------------------------

export type NetworkProxyMode = 'system' | 'env' | 'direct' | 'custom';

export interface NetworkProxyConfig {
  mode: NetworkProxyMode;
  url: string;
  username?: string | null;
  password?: string | null;
}

export type GitHubMirrorStrategy = 'auto' | 'direct' | 'ghnet' | 'ghproxy' | 'custom';

export type HuggingFaceMirrorStrategy = 'auto' | 'direct' | 'hf-mirror' | 'custom';

export type MeteredDownloadPolicy = 'allow' | 'ask' | 'block';

export interface MirrorPreferences {
  githubMirror: GitHubMirrorStrategy;
  githubCustomMirrorUrl?: string | null;
  huggingfaceMirror: HuggingFaceMirrorStrategy;
  huggingfaceCustomMirrorUrl?: string | null;
}

export interface NetworkConfig {
  /** Client-wide outbound network proxy configuration. */
  networkProxy?: NetworkProxyConfig;
  /** Mirror strategy for GitHub-hosted downloads and client updates. */
  githubMirror?: GitHubMirrorStrategy;
  /** Custom GitHub mirror prefix URL when githubMirror is 'custom'. */
  githubCustomMirrorUrl?: string;
  /** Mirror strategy for Hugging Face model downloads. */
  huggingfaceMirror?: HuggingFaceMirrorStrategy;
  /** Custom Hugging Face mirror origin URL when huggingfaceMirror is 'custom'. */
  huggingfaceCustomMirrorUrl?: string;
  /** Download policy on metered connections: 'allow' | 'ask' | 'block'. Default: 'ask'. */
  meteredDownloadPolicy?: MeteredDownloadPolicy;
}

// ---------------------------------------------------------------------------
// Caption / subtitle window
// ---------------------------------------------------------------------------

/** Caption (subtitle) overlay window settings. */
export interface CaptionConfig {
  /** Whether the caption window is locked (click-through). Default: false. */
  lockWindow?: boolean;
  /** Whether the caption window is always on top. Default: true. */
  alwaysOnTop?: boolean;
  /** Whether to start captioning on launch. Default: false. */
  startOnLaunch?: boolean;
  /** Width of the caption window in pixels. Default: 800. */
  captionWindowWidth?: number;
  /** X coordinate of the caption window in physical/screen pixels. */
  captionWindowX?: number | null;
  /** Y coordinate of the caption window in physical/screen pixels. */
  captionWindowY?: number | null;
  /** Font size of the caption text in pixels. Default: 22. */
  captionFontSize?: number;
  /** Font color of the caption text (HEX). Default: '#F4F3EF'. */
  captionFontColor?: string;
  /** Font size of the translation text in pixels. Default: 16. */
  captionTranslationFontSize?: number;
  /** Font color of the translation text (HEX). Default: '#4EC39D'. */
  captionTranslationFontColor?: string;
  /** Background color of the caption window (HEX). Default: '#1E1E21'. */
  captionBackgroundColor?: string;
  /** Background opacity of the caption window (0.0 to 1.0). Default: 0.72. */
  captionBackgroundOpacity?: number;
  /** Caption display mode: bilingual, translation only, or original only. */
  captionDisplayMode?: 'bilingual' | 'translation' | 'original';
  /** Bilingual order: original first or translation first. */
  captionBilingualOrder?: 'original_first' | 'translation_first';
  /** Caption display priority: translation main, original main, translation only, or original only. Default: 'translation_main'. */
  captionDisplayPriority?:
    | 'translation_main'
    | 'original_main'
    | 'translation_only'
    | 'original_only';
  /** Whether to enable text stroke (outline). Default: false. */
  captionTextStroke?: boolean;
  /** Stroke width in pixels (1 to 5). Default: 2. */
  captionStrokeWidth?: number;
  /** Stroke color (HEX). Default: '#1E1E21'. */
  captionStrokeColor?: string;
  /** Whether to enable text drop shadow. Default: true. */
  captionTextShadow?: boolean;
  /** Text alignment: center or left. Default: 'center'. */
  captionTextAlign?: 'center' | 'left';
  /** Disappear delay in seconds before fade-out (1.0 to 10.0). Default: 4.0. */
  captionDisappearDelay?: number;
  /** Global shortcut to toggle caption window click-through lock. Default: 'Alt+C'. */
  captionLockShortcut?: string;
  /** Whether real-time translation is enabled. */
  realtimeTranslationEnabled?: boolean;
  /** Source language for real-time translation. */
  realtimeTranslationSourceLanguage?: string;
  /** Target language for real-time translation. */
  realtimeTranslationTargetLanguage?: string;
  /** Real-time translation engine: onnx or llama-cpp. */
  realtimeTranslationEngine?: string;
  /** Selected translation model ID. */
  realtimeTranslationModelId?: string | null;
}

// ---------------------------------------------------------------------------
// Transcription parameters
// ---------------------------------------------------------------------------

/** Transcription engine parameters. */
export interface TranscriptionConfig {
  /** Selected language for transcription. */
  language: string;
  /** Selected language for live transcription. Defaults to `language`. */
  liveLanguage?: string;
  /** Selected language for batch transcription. Defaults to `language`. */
  batchLanguage?: string;
  /** Enable Timeline/Subtitle Mode (split by punctuation). */
  enableTimeline?: boolean;
  /** Enable Inverse Text Normalization. */
  enableITN?: boolean;
  /** Whether batch transcription uses VAD speech segmentation. Default: true. */
  batchVadEnabled?: boolean;
  /** Whether live pseudo-streaming models only transcribe full sentences upon VAD truncation (low compute / battery saver). Default: false. */
  liveSentenceOnly?: boolean;
  /** VAD buffer size in seconds for live recording. Default: 5. */
  liveVadBufferSize?: number;
  /** VAD buffer size in seconds for batch import. Default: 5. */
  batchVadBufferSize?: number;
  /** Max concurrent transcription tasks. Default: 2. */
  maxConcurrent?: number;
  /** GPU Acceleration for local models. Default: 'auto' */
  gpuAcceleration?: 'auto' | 'cpu' | 'vulkan' | 'metal' | 'cuda';
}

// ---------------------------------------------------------------------------
// LLM assistant
// ---------------------------------------------------------------------------

export interface PolishCustomPreset {
  /** Stable preset id. */
  id: string;
  /** User-visible preset name. */
  name: string;
  /** Context text sent to the polish prompt. */
  context: string;
}

/** LLM assistant and auto-polish settings. */
export interface LlmAssistantConfig {
  /** LLM provider settings keyed by provider. */
  llmSettings?: LlmSettings;
  /** Whether Summary is available in the transcript editor. Default: true. */
  summaryEnabled?: boolean;
  /** Selected global summary template id. */
  summaryTemplateId?: SummaryTemplateId;
  /** User-defined summary templates. */
  summaryCustomTemplates?: SummaryCustomTemplate[];
  /** Target translation language. Default: 'zh'. */
  translationLanguage?: string;
  /** Keywords for polishing. */
  polishKeywords?: string;
  /** Selected global polish preset id. */
  polishPresetId?: string;
  /** User-defined polish presets. */
  polishCustomPresets?: PolishCustomPreset[];
  /** Deprecated legacy context, retained only for migration. */
  polishContext?: string;
  /** Deprecated legacy scenario, retained only for migration. */
  polishScenario?: string;
  /** Global LLM Request timeout in seconds. */
  llmRequestTimeoutSeconds?: number;
  /** Local model VRAM release mode: 'immediate', 'standard' (5min idle TTL), or 'never'. */
  localModelReleaseMode?: 'immediate' | 'standard' | 'never';
  /** Whether live recording / caption / voice-typing ASR models pre-warm and stay resident. */
  keepLiveAsrResident?: boolean;
  /** Whether Game Mode auto-release is enabled when configured processes are in foreground. */
  gameModeEnabled?: boolean;
  /** Comma- or newline-separated executable process names for Game Mode. */
  gameModeProcessList?: string;
}

// ---------------------------------------------------------------------------
// Vocabulary / Text Replacement
// ---------------------------------------------------------------------------

/** A single text replacement rule. */
export interface TextReplacementRule {
  /** Unique ID for the rule. */
  id: string;
  /** Text to find. */
  from: string;
  /** Text to replace with. */
  to: string;
}

/** A collection of text replacement rules with shared settings. */
export interface TextReplacementRuleSet {
  /** Unique ID for the rule set. */
  id: string;
  /** Display name for the rule set. */
  name: string;
  /** Whether the rule set is currently active. */
  enabled: boolean;
  /** Whether to ignore case during matching for all rules in this set. */
  ignoreCase: boolean;
  /** List of rules in this set. */
  rules: TextReplacementRule[];
}

export interface HotwordRule {
  id: string;
  text: string;
}

export interface HotwordRuleSet {
  id: string;
  name: string;
  enabled: boolean;
  rules: HotwordRule[];
}

export interface PolishKeywordRuleSet {
  id: string;
  name: string;
  enabled: boolean;
  keywords: string;
}

export interface LegacyTextReplacementRule {
  id: string;
  from: string;
  to: string;
}

/** Vocabulary and custom dictionary settings. */
export interface VocabularyConfig {
  /** List of text replacement rule sets. */
  textReplacementSets?: TextReplacementRuleSet[];
  /** List of hotword rule sets. */
  hotwordSets?: HotwordRuleSet[];
  /** List of polish keyword rule sets. */
  polishKeywordSets?: PolishKeywordRuleSet[];
  /** Global speaker profiles library. */
  speakerProfiles?: SpeakerProfile[];
  /** Unified YAML dictionary content. */
  dictionaryContent?: string;
  /** Deprecated: Custom hotwords for ASR. Use hotwordSets instead. */
  hotwords?: string[];
  /** Deprecated: use textReplacementSets instead. */
  textReplacements?: LegacyTextReplacementRule[];
}

// ---------------------------------------------------------------------------
// Base
// ---------------------------------------------------------------------------

/** Base application configuration fields. */
export interface BaseConfig {
  /** Schema version for the configuration file. Current version: 9. */
  configVersion?: number;
}

// ---------------------------------------------------------------------------
// Voice Typing
// ---------------------------------------------------------------------------

/** Voice Typing processing mode: 'raw' (fast direct output) or 'polish' (smart LLM rewrite). */
export type VoiceTypingProcessingMode = 'raw' | 'polish';

/** Voice Typing placement strategy: 'caret' (follow cursor) or 'bottom_center' (dynamic island). */
export type VoiceTypingPlacement = 'caret' | 'bottom_center';

/** Desktop host operating systems. */
export type HostPlatform = 'windows' | 'macos' | 'linux';

/** Per-platform software list mapping. */
export interface VoiceTypingPlatformApps {
  windows: string[];
  macos: string[];
  linux: string[];
}

/** Customizable situation rule for context awareness. */
export interface VoiceTypingContextRule {
  id: string;
  name: string;
  icon?: string;
  badgeColor?: string;
  appsByPlatform: VoiceTypingPlatformApps;
  titlePatterns: string[];
  promptDirective: string;
  stripTrailingPunctuation: boolean;
  isBuiltin: boolean;
  enabled: boolean;
}

/** Voice Typing situation preset (can be 'auto', 'general', or any custom rule id). */
export type VoiceTypingContextPreset = string;
/** Voice Typing (dictation) settings. */
export interface VoiceTypingConfig {
  /** Whether voice typing feature is enabled. Default: false. */
  voiceTypingEnabled?: boolean;
  /** Global shortcut to trigger voice typing. Default: 'Alt+V'. */
  voiceTypingShortcut?: string;
  /** Global shortcut to trigger voice typing with translation. Default: 'Alt+Shift+V'. */
  voiceTypingTranslateShortcut?: string;
  /** Target language for voice typing translation. Default: 'en'. */
  voiceTypingTargetLanguage?: string;
  /** Interaction mode: 'hold' (Push-to-Talk) or 'toggle'. Default: 'hold'. */
  voiceTypingMode?: 'hold' | 'toggle';
  /** Processing mode: 'raw' (fast direct output) or 'polish' (smart LLM rewrite). Default: 'raw'. */
  voiceTypingProcessingMode?: VoiceTypingProcessingMode;
  /** Whether audio cue sounds (earcons) are enabled. Default: true. */
  voiceTypingSoundEnabled?: boolean;
  /** Whether smart CJK-Latin typography spacing is enabled. Default: true. */
  voiceTypingCjkSpacingEnabled?: boolean;
  /** Optional custom LLM prompt directive for smart polish. */
  voiceTypingPolishPrompt?: string;
  /** Placement strategy: 'caret' (follow text cursor) or 'bottom_center' (floating dynamic island). Default: 'caret'. */
  voiceTypingPlacement?: VoiceTypingPlacement;
  /** Global shortcut to trigger voice typing quick recall drawer. Default: 'Alt+Shift+H'. */
  voiceTypingQuickRecallShortcut?: string;
  /** Whether application context awareness is enabled. Default: true. */
  voiceTypingContextAwarenessEnabled?: boolean;
  /** Contextual situation preset: 'auto' | 'general' | 'developer' | 'chat' | 'formal' or custom rule id. Default: 'auto'. */
  voiceTypingContextPreset?: VoiceTypingContextPreset;
  /** Customizable contextual situation rules with per-platform software mapping. */
  voiceTypingContextRules?: VoiceTypingContextRule[];
  /** Whether to show real-time translation preview in voice typing overlay. Default: true. */
  voiceTypingRealtimePreview?: boolean;
}

// ---------------------------------------------------------------------------
// API Server
// ---------------------------------------------------------------------------

/** HTTP API Server settings. */
export interface ApiServerConfig {
  /** Whether the HTTP API Server is enabled. Default: false. */
  httpServerEnabled?: boolean;
  /** Host address for the HTTP API Server. Default: '127.0.0.1'. */
  httpServerHost?: string;
  /** Port for the HTTP API Server. Default: 14200. */
  httpServerPort?: number;
  /** API Key (Bearer token) for the HTTP API Server. Default: ''. */
  httpServerApiKey?: string;
  /** Maximum number of concurrent transcription tasks. Default: 2. */
  httpServerMaxConcurrent?: number;
  /** Maximum number of tasks waiting in the queue. Default: 100. */
  httpServerMaxQueueSize?: number;
  /** Maximum number of concurrent streaming sessions. */
  httpServerMaxStreaming?: number;
  /** Maximum file upload size in MB. Default: 50. */
  httpServerMaxUploadSizeMB?: number;
  /** Time-to-Live for completed/failed jobs in minutes. Default: 60. */
  httpServerJobTtlMinutes?: number;
  /** IP Whitelist for the API server (comma-separated, default: 'localhost'). */
  httpServerIpWhitelist?: string;
  /** Server-level GPU acceleration default for local API transcription. Default: 'auto'. */
  gpuAcceleration?: 'auto' | 'cpu' | 'vulkan' | 'metal' | 'cuda';
}

// ---------------------------------------------------------------------------
// History storage
// ---------------------------------------------------------------------------

export interface HistoryStorageConfig {
  /** Number of days to keep managed history audio files. Null keeps audio forever. Default: null. */
  historyAudioRetentionDays?: number | null;
}

// ---------------------------------------------------------------------------
// Model Context Protocol (MCP) Agent Control
// ---------------------------------------------------------------------------

export type McpPermissionMode = 'full' | 'read_only' | 'granular';

export interface McpConfig {
  /** Master switch for MCP IPC agent control server. Default: false. */
  mcpEnabled?: boolean;
  /** Permission mode for agent calls: 'full' | 'read_only' | 'granular'. Default: 'full'. */
  mcpPermissionMode?: McpPermissionMode;
  /** Whether external agents are permitted to control audio recording. Default: true. */
  mcpAllowRecording?: boolean;
  /** Whether external agents are permitted to edit transcripts & summaries. Default: true. */
  mcpAllowTranscriptEdit?: boolean;
  /** Whether external agents are permitted to perform destructive actions (deletion/discard). Default: false. */
  mcpAllowDestructive?: boolean;
  /** Whether external agents are permitted to modify desktop settings. Default: false. */
  mcpAllowSettingsUpdate?: boolean;
  /** Whether external agents are permitted to manage models. Default: true. */
  mcpAllowModelManagement?: boolean;
  /** Whether to show a desktop toast/notification on agent mutations or recording actions. Default: true. */
  mcpNotifyOnMutation?: boolean;
  /** Whether local MCP activity audit logging is enabled. Default: true. */
  mcpAuditLogEnabled?: boolean;
}

// ---------------------------------------------------------------------------
// Emby Processing Settings
// ---------------------------------------------------------------------------

export interface EmbyProcessingConfig {
  /** Emby processing overrides for ASR and translation models, subtitle mode, and external subtitle overwrite. */
  embyProcessingSettings?: EmbyToolOverrides;
}

// ---------------------------------------------------------------------------
// Media Server Settings
// ---------------------------------------------------------------------------

export interface MediaServerConfig {
  /** List of configured media server profiles. */
  mediaServers?: MediaServerProfile[];
  /** Active media server profile ID. */
  activeMediaServerId?: string;
}
// ---------------------------------------------------------------------------
// Composite AppConfig
// ---------------------------------------------------------------------------

/**
 * Full application configuration.
 *
 * This is the intersection of all domain-specific config slices.
 * Existing code that references `AppConfig` continues to work unchanged.
 */
export type AppConfig = GeneratedAppConfig &
  BaseConfig &
  UIConfig &
  ShortcutConfig &
  AudioConfig &
  ModelConfig &
  NetworkConfig &
  CaptionConfig &
  TranscriptionConfig &
  VocabularyConfig &
  VoiceTypingConfig &
  ApiServerConfig &
  LlmAssistantConfig &
  HistoryStorageConfig &
  McpConfig &
  EmbyProcessingConfig &
  MediaServerConfig;
