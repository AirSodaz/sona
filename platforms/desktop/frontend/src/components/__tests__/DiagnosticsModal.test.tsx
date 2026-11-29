import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { DiagnosticsModal } from '../DiagnosticsModal';

const mocks = vi.hoisted(() => ({
  collectSnapshot: vi.fn(),
  requestMicrophonePermission: vi.fn(),
  retryWarmup: vi.fn(),
  invoke: vi.fn(),
  saveDialog: vi.fn(),
  writeTextFile: vi.fn(),
  clipboardWriteText: vi.fn(),
}));

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      (options?.defaultValue as string | undefined) ?? key,
  }),
  initReactI18next: {
    type: '3rdParty',
    init: () => undefined,
  },
}));

vi.mock('../../services/diagnosticsService', () => ({
  diagnosticsService: {
    collectSnapshot: mocks.collectSnapshot,
  },
}));

vi.mock('../../services/audioDeviceService', () => ({
  requestMicrophonePermission: mocks.requestMicrophonePermission,
}));

vi.mock('../../services/voiceTypingService', () => ({
  voiceTypingService: {
    retryWarmup: mocks.retryWarmup,
  },
}));

vi.mock('../../services/tauri/platform/dialog', () => ({
  saveDialog: (...args: unknown[]) => mocks.saveDialog(...args),
}));

vi.mock('../../services/tauri/platform/fs', () => ({
  writeTextFile: (...args: unknown[]) => mocks.writeTextFile(...args),
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: mocks.invoke,
}));

const snapshot = {
  scannedAt: '2026-04-28T09:00:00.000Z',
  runtimeEnvironment: {
    ffmpegPath: 'C:\\app\\ffmpeg.exe',
    ffmpegExists: true,
    logDirPath: 'C:\\app\\logs',
    builtinAudioDecoderReady: true,
  },
  hardware: {
    gpuAvailable: true,
    gpuProbeError: null,
    cudaAddon: null,
    os: 'windows',
    arch: 'x86_64',
  },
  healthSummary: {
    overallStatus: 'failed' as const,
    readyCount: 1,
    warningCount: 1,
    issueCount: 0,
    infoCount: 0,
    totalCount: 2,
    headline: '1 warning(s) detected',
    summary: 'Core features can run, though optional capabilities or fallbacks need review.',
  },
  pinnedIssues: [
    {
      id: 'microphone-permission',
      title: 'Microphone Permission',
      description: 'Microphone access has not been granted yet.',
      status: 'warning' as const,
      meta: 'Automatic',
      action: {
        kind: 'request_microphone_permission' as const,
        label: 'Request Permission',
      },
    },
  ],
  overview: [
    {
      id: 'live-record',
      title: 'Live Record',
      description: 'Model, VAD, permission, and microphone selection for real-time capture.',
      status: 'failed' as const,
      targetSectionId: 'input-capture',
      action: {
        kind: 'open_settings' as const,
        label: 'Open Model Settings',
        settingsTab: 'models' as const,
      },
    },
  ],
  sections: [
    {
      id: 'models',
      title: 'Models',
      description: 'Check local transcription models.',
      checks: [
        {
          id: 'live-model',
          title: 'Live Record Model',
          description: 'The selected model is configured and reachable.',
          status: 'ready' as const,
        },
      ],
    },
    {
      id: 'input-capture',
      title: 'Input & Capture',
      description: 'Check permissions and device availability.',
      checks: [
        {
          id: 'microphone-permission',
          title: 'Microphone Permission',
          description: 'Microphone access has not been granted yet.',
          status: 'warning' as const,
          meta: 'Automatic',
          action: {
            kind: 'request_microphone_permission' as const,
            label: 'Request Permission',
          },
        },
      ],
    },
    {
      id: 'runtime-environment',
      title: 'Runtime & Environment',
      description: 'Check runtime dependencies.',
      checks: [
        {
          id: 'voice-typing',
          title: 'Voice Typing Runtime',
          description: 'Voice Typing is currently turned off.',
          status: 'info' as const,
          action: {
            kind: 'open_tool' as const,
            label: 'Open Voice Typing',
            toolId: 'voice_typing' as const,
          },
        },
      ],
    },
  ],
  metricCards: [
    {
      id: 'live-pipeline',
      title: 'Live Transcription Pipeline',
      subtitle: 'Active live audio sources and shared recognizer pipelines.',
      status: 'ready' as const,
      tiles: [
        { id: 'sources', label: 'Active Sources', value: '1', tone: 'ready' as const },
        { id: 'pipelines', label: 'Pipelines', value: '1' },
      ],
    },
  ],
};

describe('DiagnosticsModal', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.collectSnapshot.mockResolvedValue(snapshot);
    mocks.requestMicrophonePermission.mockResolvedValue(true);
    mocks.retryWarmup.mockResolvedValue(undefined);
    mocks.invoke.mockResolvedValue(undefined);
    mocks.saveDialog.mockResolvedValue('C:\\temp\\sona-diagnostics.json');
    mocks.writeTextFile.mockResolvedValue(undefined);
    mocks.clipboardWriteText.mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: {
        writeText: mocks.clipboardWriteText,
      },
    });
  });

  it('loads diagnostics when opened and renders layered workbench content', async () => {
    render(
      <DiagnosticsModal
        isOpen={true}
        onClose={vi.fn()}
        onOpenSettingsTab={vi.fn()}
        onRunFirstRunSetup={vi.fn()}
      />
    );

    expect(await screen.findByText('Model & Environment Diagnostics')).toBeDefined();
    expect(screen.getByRole('button', { name: 'Close' }).classList.contains('btn-md')).toBe(true);
    expect(screen.getByRole('button', { name: 'Refresh' }).classList.contains('btn-md')).toBe(true);
    expect(screen.getByRole('button', { name: 'Copy Report' })).toBeDefined();
    screen.getByText('1 warning(s) detected');
    screen.getByText('Recommended Fixes');
    screen.getByText('Live Record');
    screen.getByText('Input & Capture');
    screen.getByText('Automatic');
    screen.getByText('Live Transcription Pipeline');
    expect(mocks.collectSnapshot.mock.calls.length).toBeGreaterThan(0);
  });

  it('renders a back button when opened from settings', async () => {
    render(
      <DiagnosticsModal
        isOpen={true}
        onClose={vi.fn()}
        onOpenSettingsTab={vi.fn()}
        onRunFirstRunSetup={vi.fn()}
        origin="settings"
        onBack={vi.fn()}
      />
    );

    await screen.findByText('Model & Environment Diagnostics');

    screen.getByRole('button', { name: 'Back' });
  });

  it('filters to issues only and hides healthy sections', async () => {
    render(
      <DiagnosticsModal
        isOpen={true}
        onClose={vi.fn()}
        onOpenSettingsTab={vi.fn()}
        onRunFirstRunSetup={vi.fn()}
      />
    );

    await screen.findByText('Live Record Model');

    fireEvent.click(screen.getByRole('tab', { name: 'Issues Only (1)' }));

    expect(screen.queryByText('Live Record Model')).toBeNull();
    expect(screen.queryByText('Live Transcription Pipeline')).toBeNull();
    expect(screen.getByText('Input & Capture')).toBeDefined();
  });

  it('copies sanitized Markdown report and exports JSON via SplitButton', async () => {
    render(
      <DiagnosticsModal
        isOpen={true}
        onClose={vi.fn()}
        onOpenSettingsTab={vi.fn()}
        onRunFirstRunSetup={vi.fn()}
      />
    );

    fireEvent.click(await screen.findByRole('button', { name: 'Copy Report' }));

    await waitFor(() => {
      expect(mocks.clipboardWriteText).toHaveBeenCalledTimes(1);
    });
    expect(mocks.clipboardWriteText.mock.calls[0]?.[0]).toContain('# Sona Diagnostics Report');

    fireEvent.click(screen.getByRole('button', { name: 'More diagnostic report actions' }));
    fireEvent.click(await screen.findByText('Export JSON Report...'));

    await waitFor(() => {
      expect(mocks.saveDialog).toHaveBeenCalledTimes(1);
      expect(mocks.writeTextFile).toHaveBeenCalledWith(
        'C:\\temp\\sona-diagnostics.json',
        expect.stringContaining('"overallStatus"')
      );
    });
  });

  it('forwards open-settings actions to the requested settings tab', async () => {
    const onOpenSettingsTab = vi.fn();

    render(
      <DiagnosticsModal
        isOpen={true}
        onClose={vi.fn()}
        onOpenSettingsTab={onOpenSettingsTab}
        onRunFirstRunSetup={vi.fn()}
      />
    );

    fireEvent.click(await screen.findByRole('button', { name: 'Open Model Settings' }));

    expect(onOpenSettingsTab).toHaveBeenCalledWith('models');
  });

  it('forwards open-tool actions directly to the requested tool', async () => {
    const onOpenTool = vi.fn();

    render(
      <DiagnosticsModal
        isOpen={true}
        onClose={vi.fn()}
        onOpenSettingsTab={vi.fn()}
        onOpenTool={onOpenTool}
        onRunFirstRunSetup={vi.fn()}
      />
    );

    fireEvent.click(await screen.findByRole('button', { name: 'Open Voice Typing' }));

    expect(onOpenTool).toHaveBeenCalledWith('voice_typing');
  });

  it('requests microphone permission and refreshes the snapshot after the action completes', async () => {
    render(
      <DiagnosticsModal
        isOpen={true}
        onClose={vi.fn()}
        onOpenSettingsTab={vi.fn()}
        onRunFirstRunSetup={vi.fn()}
      />
    );

    await screen.findByText('Input & Capture');
    const callCountBeforeAction = mocks.collectSnapshot.mock.calls.length;

    const permissionButtons = await screen.findAllByRole('button', { name: 'Request Permission' });
    fireEvent.click(permissionButtons[0]);

    await waitFor(() => {
      expect(mocks.requestMicrophonePermission).toHaveBeenCalledTimes(1);
      expect(mocks.collectSnapshot.mock.calls.length).toBeGreaterThan(callCountBeforeAction);
    });
  });

  it('ignores stale diagnostics responses when a newer refresh resolves first', async () => {
    let resolveFirst!: (value: typeof snapshot) => void;
    let resolveSecond!: (value: typeof snapshot) => void;
    const firstPromise = new Promise<typeof snapshot>((resolve) => {
      resolveFirst = resolve;
    });
    const secondPromise = new Promise<typeof snapshot>((resolve) => {
      resolveSecond = resolve;
    });

    mocks.collectSnapshot.mockReset();
    mocks.collectSnapshot.mockReturnValueOnce(firstPromise).mockReturnValueOnce(secondPromise);

    const { rerender } = render(
      <DiagnosticsModal
        isOpen={true}
        onClose={vi.fn()}
        onOpenSettingsTab={vi.fn()}
        onRunFirstRunSetup={vi.fn()}
        scanTrigger={0}
      />
    );

    await waitFor(() => {
      expect(mocks.collectSnapshot).toHaveBeenCalledTimes(1);
    });

    rerender(
      <DiagnosticsModal
        isOpen={true}
        onClose={vi.fn()}
        onOpenSettingsTab={vi.fn()}
        onRunFirstRunSetup={vi.fn()}
        scanTrigger={1}
      />
    );
    await waitFor(() => {
      expect(mocks.collectSnapshot).toHaveBeenCalledTimes(2);
    });

    resolveSecond({
      ...snapshot,
      healthSummary: {
        ...snapshot.healthSummary,
        headline: 'Fresh scan result',
      },
    });
    expect(await screen.findByText('Fresh scan result')).toBeDefined();

    resolveFirst({
      ...snapshot,
      healthSummary: {
        ...snapshot.healthSummary,
        headline: 'Stale scan result',
      },
    });

    await waitFor(() => {
      expect(screen.getByText('Fresh scan result')).toBeDefined();
      expect(screen.queryByText('Stale scan result')).toBeNull();
    });
  });
});
