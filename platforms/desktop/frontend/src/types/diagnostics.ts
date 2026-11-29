import type {
  DeviceProbeInput,
  DiagnosticsConfigInput,
  DiagnosticsCoreSnapshot,
  HardwareDiagnosticsSnapshot,
  LiveTranscriptionDiagnosticsSnapshot,
  ModelRuleInput,
  ModelRulesInput,
  ModelSummaryInput,
  PathStatusesInput,
  SelectedModelsInput,
  VoiceTypingReadinessInput,
} from '../bindings';
import type { RuntimeEnvironmentStatus } from './runtime';
import type { SettingsTab } from './settings';
import type { ToolId } from './tools';
import type { VoiceTypingReadinessSnapshot } from './voiceTyping';

export interface DeviceOption {
  label: string;
  value: string;
}

export type MicrophonePermissionState = PermissionState | 'unsupported';
export type DeviceProbeSource = 'native' | 'browser' | 'fallback';

export interface DeviceProbeResult {
  options: DeviceOption[];
  available: boolean;
  source: DeviceProbeSource;
  errorMessage?: string;
}

export type DiagnosticsConfigFacts = Required<DiagnosticsConfigInput>;
export type ModelSummaryFacts = ModelSummaryInput;
export type ModelRuleFacts = ModelRuleInput;
export type DiagnosticsSelectedModelsFacts = SelectedModelsInput;
export type DiagnosticsModelRulesFacts = ModelRulesInput;
export type DiagnosticsPathStatusesFacts = PathStatusesInput;
export type DeviceProbeFacts = DeviceProbeInput;
export type HardwareDiagnosticsFacts = HardwareDiagnosticsSnapshot;
export type LiveTranscriptionFacts = LiveTranscriptionDiagnosticsSnapshot;
export type VoiceTypingReadinessFacts = Omit<VoiceTypingReadinessInput, 'state'> & {
  state: VoiceTypingReadinessSnapshot['state'];
};

export interface DiagnosticsCoreInput {
  config: DiagnosticsConfigFacts;
  permissionState: MicrophonePermissionState;
  microphoneProbe: DeviceProbeResult;
  systemAudioProbe: DeviceProbeResult;
  voiceTypingReadiness: VoiceTypingReadinessSnapshot;
}

export type DiagnosticsCoreFactsSnapshot = Omit<
  DiagnosticsCoreSnapshot,
  'config' | 'permissionState' | 'voiceTypingReadiness' | 'hardware'
> & {
  config: DiagnosticsConfigFacts;
  permissionState: MicrophonePermissionState;
  voiceTypingReadiness: VoiceTypingReadinessFacts;
  hardware?: HardwareDiagnosticsFacts;
};

export type DiagnosticStatus = 'ready' | 'warning' | 'missing' | 'failed' | 'info';

export type DiagnosticCategory =
  | 'models'
  | 'input-capture'
  | 'hardware'
  | 'runtime-environment'
  | 'asr-performance';

export type DiagnosticAction =
  | {
      kind: 'open_settings';
      label: string;
      settingsTab: SettingsTab;
    }
  | {
      kind: 'open_tool';
      label: string;
      toolId: ToolId;
    }
  | {
      kind: 'request_microphone_permission';
      label: string;
    }
  | {
      kind: 'retry_voice_typing_warmup';
      label: string;
    }
  | {
      kind: 'run_first_run_setup';
      label: string;
    }
  | {
      kind: 'open_log_folder';
      label: string;
    };

export interface DiagnosticCheck {
  id: string;
  title: string;
  description: string;
  status: DiagnosticStatus;
  category?: DiagnosticCategory;
  sectionId?: string;
  sectionTitle?: string;
  action?: DiagnosticAction;
  meta?: string;
  recommendation?: string;
}

export interface DiagnosticSection {
  id: string;
  title: string;
  description?: string;
  checks: DiagnosticCheck[];
}

export interface DiagnosticOverviewCard {
  id: string;
  title: string;
  description: string;
  status: DiagnosticStatus;
  targetSectionId?: string;
  action?: DiagnosticAction;
}

export interface DiagnosticsHealthSummary {
  overallStatus: DiagnosticStatus;
  readyCount: number;
  warningCount: number;
  issueCount: number;
  infoCount: number;
  totalCount: number;
  headline: string;
  summary: string;
  primaryAction?: DiagnosticAction;
}

export interface DiagnosticMetricTile {
  id: string;
  label: string;
  value: string;
  tone?: 'neutral' | 'ready' | 'warning' | 'info';
}

export interface DiagnosticMetricCard {
  id: string;
  title: string;
  subtitle: string;
  status: DiagnosticStatus;
  emptyMessage?: string;
  tiles: DiagnosticMetricTile[];
  meta?: string;
}

export interface DiagnosticsSnapshot {
  scannedAt: string;
  healthSummary: DiagnosticsHealthSummary;
  pinnedIssues: DiagnosticCheck[];
  overview: DiagnosticOverviewCard[];
  sections: DiagnosticSection[];
  metricCards: DiagnosticMetricCard[];
  runtimeEnvironment: RuntimeEnvironmentStatus;
  hardware?: HardwareDiagnosticsFacts;
  liveTranscription?: LiveTranscriptionFacts;
  coreSnapshot?: DiagnosticsCoreFactsSnapshot;
}

export type { RuntimeEnvironmentStatus } from './runtime';
