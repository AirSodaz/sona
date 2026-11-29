import type { DiagnosticAction, DiagnosticCheck, DiagnosticStatus } from '../../types/diagnostics';
import type { RuntimePathStatus } from '../../types/runtime';
import type { SettingsTab } from '../../types/settings';
import type { Translate } from './types';

export interface PathPolicyCheckArgs {
  id: string;
  title: string;
  selectedPath: string;
  pathStatus?: RuntimePathStatus | null;
  missingSelectionStatus: DiagnosticStatus;
  missingSelectionDescription: string;
  missingPathStatus: DiagnosticStatus;
  missingPathDescription: string;
  unknownPathStatus: DiagnosticStatus;
  unknownPathDescription: string;
  readyDescription: string;
  action?: DiagnosticAction;
  missingPathMeta?: string;
  unknownPathMeta?: string;
  readyMeta?: string;
}

export function tr(
  t: Translate,
  key: string,
  defaultValue: string,
  params?: Record<string, unknown>
): string {
  return t(key, {
    defaultValue,
    ...(params ?? {}),
  });
}

export function runtimeMessage(t: Translate, message: string): string {
  return tr(t, 'diagnostics.runtime_message', message);
}

export function openSettingsAction(
  t: Translate,
  settingsTab: SettingsTab,
  labelKey: string,
  defaultValue: string
): DiagnosticAction {
  return {
    kind: 'open_settings',
    label: tr(t, labelKey, defaultValue),
    settingsTab,
  };
}

export function openModelSettingsAction(t: Translate): DiagnosticAction {
  return openSettingsAction(
    t,
    'models',
    'settings.diagnostics.open_model_settings',
    'Open Model Settings'
  );
}

export function openInputDeviceAction(t: Translate): DiagnosticAction {
  return openSettingsAction(
    t,
    'microphone',
    'settings.diagnostics.open_input_device',
    'Open Input Device'
  );
}

export function openVoiceTypingAction(t: Translate): DiagnosticAction {
  return {
    kind: 'open_tool',
    label: tr(t, 'settings.diagnostics.open_voice_typing', 'Open Voice Typing'),
    toolId: 'voice_typing',
  };
}

export function requestMicrophonePermissionAction(t: Translate): DiagnosticAction {
  return {
    kind: 'request_microphone_permission',
    label: tr(t, 'settings.diagnostics.request_permission', 'Request Permission'),
  };
}

export function retryVoiceTypingWarmupAction(t: Translate): DiagnosticAction {
  return {
    kind: 'retry_voice_typing_warmup',
    label: tr(t, 'settings.diagnostics.retry_warmup', 'Retry Warm-up'),
  };
}

export function runFirstSetupAction(t: Translate): DiagnosticAction {
  return {
    kind: 'run_first_run_setup',
    label: tr(t, 'settings.diagnostics.run_first_setup', 'Run First Run Setup'),
  };
}

export function openLogFolderAction(t: Translate): DiagnosticAction {
  return {
    kind: 'open_log_folder',
    label: tr(t, 'settings.about_open_logs', 'Open Log Folder'),
  };
}

export function check(
  id: string,
  title: string,
  status: DiagnosticStatus,
  description: string,
  action?: DiagnosticAction,
  meta?: string
): DiagnosticCheck {
  return {
    id,
    title,
    description,
    status,
    action,
    meta,
  };
}

export function buildModelPathPolicyCheck(args: PathPolicyCheckArgs): DiagnosticCheck {
  if (args.selectedPath.trim().length === 0) {
    return check(
      args.id,
      args.title,
      args.missingSelectionStatus,
      args.missingSelectionDescription,
      args.action
    );
  }

  if (args.pathStatus?.kind === 'missing') {
    return check(
      args.id,
      args.title,
      args.missingPathStatus,
      args.missingPathDescription,
      args.action,
      args.missingPathMeta
    );
  }

  if (args.pathStatus?.kind === 'unknown') {
    return check(
      args.id,
      args.title,
      args.unknownPathStatus,
      args.unknownPathDescription,
      args.action,
      args.unknownPathMeta
    );
  }

  return check(args.id, args.title, 'ready', args.readyDescription, undefined, args.readyMeta);
}

export function statusPriority(status: DiagnosticStatus): number {
  switch (status) {
    case 'failed':
      return 4;
    case 'missing':
      return 3;
    case 'warning':
      return 2;
    case 'info':
      return 1;
    case 'ready':
    default:
      return 0;
  }
}

export function pickWorseStatus(statuses: DiagnosticStatus[]): DiagnosticStatus {
  return statuses.reduce<DiagnosticStatus>(
    (worst, status) => (statusPriority(status) > statusPriority(worst) ? status : worst),
    'ready'
  );
}

export function isActionableIssueStatus(status: DiagnosticStatus): boolean {
  return status === 'failed' || status === 'missing' || status === 'warning';
}

export function getActionBusyKey(action: DiagnosticAction): string {
  switch (action.kind) {
    case 'open_settings':
      return `${action.kind}:${action.settingsTab}`;
    case 'open_tool':
      return `${action.kind}:${action.toolId}`;
    default:
      return action.kind;
  }
}
