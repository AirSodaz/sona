import type {
  DiagnosticAction,
  DiagnosticCheck,
  DiagnosticOverviewCard,
  DiagnosticSection,
  DiagnosticStatus,
  DiagnosticsCoreFactsSnapshot,
  DiagnosticsHealthSummary,
} from '../../types/diagnostics';
import {
  isActionableIssueStatus,
  openInputDeviceAction,
  openModelSettingsAction,
  pickWorseStatus,
  runFirstSetupAction,
  statusPriority,
  tr,
} from './helpers';
import type { BuiltChecks, Translate } from './types';

function overviewCard(
  id: string,
  title: string,
  description: string,
  statuses: DiagnosticStatus[],
  targetSectionId: string,
  action?: DiagnosticAction
): DiagnosticOverviewCard {
  return {
    id,
    title,
    description,
    status: pickWorseStatus(statuses),
    targetSectionId,
    action,
  };
}

function liveRecordOverviewAction(t: Translate, checks: BuiltChecks): DiagnosticAction | undefined {
  if (checks.model.liveModelCheck.status !== 'ready' || checks.model.vadCheck.status !== 'ready') {
    return openModelSettingsAction(t);
  }
  if (checks.input.permissionCheck.action) {
    return checks.input.permissionCheck.action;
  }
  if (checks.input.microphoneCheck.action) {
    return openInputDeviceAction(t);
  }
  return undefined;
}

function batchImportOverviewAction(
  t: Translate,
  checks: BuiltChecks
): DiagnosticAction | undefined {
  if (
    checks.model.batchModelCheck.status !== 'ready' ||
    checks.model.punctuationCheck.status === 'warning'
  ) {
    return openModelSettingsAction(t);
  }
  if (checks.runtime.builtinDecoderCheck.status !== 'ready') {
    return checks.runtime.builtinDecoderCheck.action ?? openInputDeviceAction(t);
  }
  if (checks.runtime.ffmpegCheck.status === 'warning') {
    return checks.runtime.ffmpegCheck.action ?? openInputDeviceAction(t);
  }
  return undefined;
}

export function buildOverviewCards(
  t: Translate,
  snapshot: DiagnosticsCoreFactsSnapshot,
  checks: BuiltChecks
): DiagnosticOverviewCard[] {
  return [
    overviewCard(
      'first-run',
      tr(t, 'settings.diagnostics.first_run_card', 'First Run Setup'),
      snapshot.onboardingReady
        ? tr(t, 'settings.diagnostics.first_run_ready', 'Recommended local models are configured.')
        : tr(
            t,
            'settings.diagnostics.first_run_missing',
            'The recommended batch setup is still incomplete.'
          ),
      [
        snapshot.onboardingReady ? 'ready' : 'missing',
        checks.input.permissionCheck.status === 'failed'
          ? 'warning'
          : checks.input.permissionCheck.status,
      ],
      'models',
      snapshot.onboardingReady ? undefined : runFirstSetupAction(t)
    ),
    overviewCard(
      'live-record',
      tr(t, 'settings.diagnostics.live_record_card', 'Live Record'),
      tr(
        t,
        'settings.diagnostics.live_record_card_description',
        'Model, VAD, permission, and microphone selection for real-time capture.'
      ),
      [
        checks.model.liveModelCheck.status,
        checks.model.vadCheck.status,
        checks.input.permissionCheck.status,
        checks.input.microphoneCheck.status,
      ],
      'input-capture',
      liveRecordOverviewAction(t, checks)
    ),
    overviewCard(
      'batch-import',
      tr(t, 'settings.diagnostics.batch_import_card', 'Batch Import'),
      tr(
        t,
        'settings.diagnostics.batch_import_card_description',
        'Batch model and bundled media decoding support for file processing.'
      ),
      [
        checks.model.batchModelCheck.status,
        checks.model.punctuationCheck.status,
        checks.runtime.builtinDecoderCheck.status,
        checks.runtime.ffmpegCheck.status === 'info' ? 'ready' : checks.runtime.ffmpegCheck.status,
      ],
      checks.model.batchModelCheck.status === 'ready' &&
        checks.model.punctuationCheck.status !== 'warning' &&
        (checks.runtime.builtinDecoderCheck.status !== 'ready' ||
          checks.runtime.ffmpegCheck.status === 'warning')
        ? 'runtime-environment'
        : 'models',
      batchImportOverviewAction(t, checks)
    ),
    overviewCard(
      'voice-typing',
      tr(t, 'settings.diagnostics.voice_typing_card', 'Voice Typing'),
      tr(
        t,
        'settings.diagnostics.voice_typing_card_description',
        'Shortcut, live model reuse, and runtime warm-up for dictation.'
      ),
      [checks.runtime.voiceTypingCheck.status],
      'runtime-environment',
      checks.runtime.voiceTypingCheck.action
    ),
  ];
}

export function buildSections(t: Translate, checks: BuiltChecks): DiagnosticSection[] {
  const hardwareChecks = [checks.hardware.gpuCheck];
  if (checks.hardware.cudaAddonCheck) {
    hardwareChecks.push(checks.hardware.cudaAddonCheck);
  }

  const rawSections: Array<DiagnosticSection & { category: DiagnosticCheck['category'] }> = [
    {
      id: 'models',
      category: 'models',
      title: tr(t, 'settings.diagnostics.models_section', 'Models'),
      description: tr(
        t,
        'settings.diagnostics.models_section_description',
        'Check that local transcription models and required dependencies are present.'
      ),
      checks: [
        checks.model.liveModelCheck,
        checks.model.batchModelCheck,
        checks.model.vadCheck,
        checks.model.punctuationCheck,
      ],
    },
    {
      id: 'input-capture',
      category: 'input-capture',
      title: tr(t, 'settings.diagnostics.input_section', 'Input & Capture'),
      description: tr(
        t,
        'settings.diagnostics.input_section_description',
        'Check permissions and the availability of input or capture devices.'
      ),
      checks: [
        checks.input.permissionCheck,
        checks.input.microphoneCheck,
        checks.input.systemAudioCheck,
      ],
    },
    {
      id: 'hardware',
      category: 'hardware',
      title: tr(t, 'settings.diagnostics.hardware_section', 'Hardware & Acceleration'),
      description: tr(
        t,
        'settings.diagnostics.hardware_section_description',
        'Review GPU availability, active acceleration mode, and CUDA runtime dependencies.'
      ),
      checks: hardwareChecks,
    },
    {
      id: 'runtime-environment',
      category: 'runtime-environment',
      title: tr(t, 'settings.diagnostics.runtime_section', 'Runtime & Environment'),
      description: tr(
        t,
        'settings.diagnostics.runtime_section_description',
        'Check background runtime readiness and packaged environment dependencies.'
      ),
      checks: [
        checks.runtime.voiceTypingCheck,
        checks.runtime.builtinDecoderCheck,
        checks.runtime.ffmpegCheck,
        checks.runtime.logDirCheck,
      ],
    },
  ];

  return rawSections.map((section) => ({
    id: section.id,
    title: section.title,
    description: section.description,
    checks: section.checks.map((item) => ({
      ...item,
      category: section.category,
      sectionId: section.id,
      sectionTitle: section.title,
    })),
  }));
}

export function collectPinnedIssues(sections: DiagnosticSection[]): DiagnosticCheck[] {
  return sections
    .flatMap((section) => section.checks)
    .filter((item) => isActionableIssueStatus(item.status))
    .sort((a, b) => statusPriority(b.status) - statusPriority(a.status));
}

export function buildHealthSummary(
  t: Translate,
  sections: DiagnosticSection[],
  pinnedIssues: DiagnosticCheck[]
): DiagnosticsHealthSummary {
  const allChecks = sections.flatMap((section) => section.checks);
  const readyCount = allChecks.filter((item) => item.status === 'ready').length;
  const warningCount = allChecks.filter((item) => item.status === 'warning').length;
  const issueCount = allChecks.filter(
    (item) => item.status === 'failed' || item.status === 'missing'
  ).length;
  const infoCount = allChecks.filter((item) => item.status === 'info').length;
  const overallStatus: DiagnosticStatus =
    issueCount > 0
      ? pickWorseStatus(
          allChecks
            .filter((item) => item.status === 'failed' || item.status === 'missing')
            .map((item) => item.status)
        )
      : warningCount > 0
        ? 'warning'
        : readyCount > 0
          ? 'ready'
          : 'info';

  let headline: string;
  let summary: string;

  if (issueCount > 0) {
    headline = tr(
      t,
      'settings.diagnostics.health_blocked',
      '{{count}} blocking issue(s) need attention',
      { count: issueCount }
    );
    summary = tr(
      t,
      'settings.diagnostics.health_blocked_desc',
      'Resolve the pinned items below to restore full local transcription readiness.'
    );
  } else if (warningCount > 0) {
    headline = tr(t, 'settings.diagnostics.health_warnings', '{{count}} warning(s) detected', {
      count: warningCount,
    });
    summary = tr(
      t,
      'settings.diagnostics.health_warnings_desc',
      'Core features can run, though optional capabilities or fallbacks need review.'
    );
  } else {
    headline = tr(t, 'settings.diagnostics.health_ready', 'All local diagnostics checks passed');
    summary = tr(
      t,
      'settings.diagnostics.health_ready_desc',
      'Models, input devices, hardware acceleration, and runtime dependencies are ready.'
    );
  }

  return {
    overallStatus,
    readyCount,
    warningCount,
    issueCount,
    infoCount,
    totalCount: allChecks.length,
    headline,
    summary,
    primaryAction: pinnedIssues.find((item) => item.action)?.action,
  };
}
