import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  getPermissionState: vi.fn(),
  probeMicrophones: vi.fn(),
  probeSystemAudio: vi.fn(),
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: mocks.invoke,
}));

vi.mock('../audioDeviceService', () => ({
  getMicrophonePermissionState: mocks.getPermissionState,
  probeMicrophoneDeviceOptions: mocks.probeMicrophones,
  probeSystemAudioDeviceOptions: mocks.probeSystemAudio,
}));

import { DEFAULT_CONFIG, useConfigStore } from '../../stores/configStore';
import { useOnboardingStore } from '../../stores/onboardingStore';
import { useVoiceTypingRuntimeStore } from '../../stores/voiceTypingRuntimeStore';
import {
  formatDiagnosticsJson,
  formatDiagnosticsMarkdown,
  sanitizeDiagnosticPath,
} from '../diagnostics/reportExporter';
import { diagnosticsService } from '../diagnosticsService';

const STREAMING_SENSEVOICE_PATH =
  'C:\\models\\sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17';
const BATCH_QWEN_PATH = 'C:\\models\\qwen3-asr-0.6b-q8-gguf';
const VAD_PATH = 'C:\\models\\silero_vad.onnx';

const runtimeEnvironment = {
  ffmpegPath: 'C:\\app\\ffmpeg.exe',
  ffmpegExists: true,
  logDirPath: 'C:\\app\\logs',
  builtinAudioDecoderReady: true,
};
let coreSnapshot: unknown;

function t(key: string, options?: Record<string, unknown>) {
  const translated: Record<string, string> = {
    'settings.diagnostics.open_model_settings': '打开模型设置',
    'settings.diagnostics.request_permission': '请求权限',
    'settings.mic_auto': '自动',
  };

  return translated[key] ?? (options?.defaultValue as string | undefined) ?? key;
}

function makeCoreSnapshot() {
  return {
    scannedAt: '2026-05-03T00:00:00.000Z',
    runtimeEnvironment,
    config: {
      streamingModelPath: STREAMING_SENSEVOICE_PATH,
      batchModelPath: BATCH_QWEN_PATH,
      vadModelPath: VAD_PATH,
      punctuationModelPath: '',
      microphoneId: 'default',
      ffmpegEnabled: false,
      ffmpegPath: '',
      gpuAcceleration: 'auto',
    },
    selectedModels: {
      live: { id: 'sensevoice-live', name: 'SenseVoice Live' },
      batch: { id: 'qwen-batch', name: 'Qwen Batch' },
    },
    modelRules: {
      live: { requiresVad: true, requiresPunctuation: false },
      batch: { requiresVad: false, requiresPunctuation: false },
    },
    pathStatuses: {
      liveModel: { path: STREAMING_SENSEVOICE_PATH, kind: 'directory', error: null },
      batchModel: { path: BATCH_QWEN_PATH, kind: 'directory', error: null },
      vad: { path: VAD_PATH, kind: 'file', error: null },
      punctuation: null,
    },
    permissionState: 'prompt',
    microphoneProbe: {
      options: [{ label: 'Auto', value: 'default' }],
      available: true,
      source: 'native',
      errorMessage: null,
    },
    systemAudioProbe: {
      options: [{ label: 'Auto', value: 'default' }],
      available: true,
      source: 'native',
      errorMessage: null,
    },
    voiceTypingReadiness: {
      state: 'off',
      shortcutConfigured: false,
      liveModelConfigured: true,
      requiresVad: true,
      vadConfigured: true,
      shortcutRegistration: 'idle',
      warmup: 'idle',
      inputDeviceState: 'off',
      runtimeState: 'off',
      lastErrorSource: null,
      lastErrorMessage: null,
    },
    asrRuntimeMetrics: {
      modelLoad: null,
      liveInference: null,
      batchInference: null,
    },
    liveTranscription: {
      activeSources: 1,
      activePipelines: 1,
      activeConsumers: 2,
      sharedPipelines: 1,
      avoidedFeedCount: 5,
    },
    hardware: {
      gpuAvailable: true,
      gpuProbeError: null,
      cudaAddon: {
        isInstalled: true,
        isActive: true,
        isCompatible: true,
        path: 'C:\\Users\\alice\\AppData\\Local\\sona\\runtimes\\cuda',
        missingFiles: [],
        validationError: null,
        version: '1.0.0',
        cudaVersion: '12.4',
        llamaCppRef: 'abc',
        sherpaOnnxVersion: '1.10',
        requiredLlamaCppRef: 'abc',
        requiredSherpaOnnxVersion: '1.10',
        requiredVersion: null,
        requiredCudaVersion: null,
        downloadUrl: null,
        expectedSha256: null,
        updateAvailable: false,
        updateCheckError: null,
      },
      os: 'windows',
      arch: 'x86_64',
    },
    onboardingReady: true,
    punctuationRequired: false,
  };
}

function assertCoreSnapshotHasNoUiSpec(value: unknown) {
  expect(value).not.toHaveProperty('overview');
  expect(value).not.toHaveProperty('sections');
  expect(JSON.stringify(value)).not.toContain('settings.diagnostics.open_model_settings');
  expect(JSON.stringify(value)).not.toContain('settingsTab');
}

function setInvokeMock() {
  mocks.invoke.mockImplementation(async (command: string) => {
    if (command === 'get_diagnostics_core_snapshot') {
      return coreSnapshot;
    }

    throw new Error(`Unexpected command: ${command}`);
  });
}

describe('diagnosticsService', () => {
  beforeEach(() => {
    vi.clearAllMocks();

    useConfigStore.setState({
      config: {
        ...DEFAULT_CONFIG,
      },
    });
    useOnboardingStore.setState({
      persistedState: { version: 1, status: 'pending' },
    });
    useVoiceTypingRuntimeStore.getState().resetRuntimeStatus();

    mocks.getPermissionState.mockResolvedValue('prompt');
    mocks.probeMicrophones.mockResolvedValue({
      options: [
        { label: 'Auto', value: 'default' },
        { label: 'USB Mic', value: 'usb-mic' },
      ],
      available: true,
      source: 'native',
    });
    mocks.probeSystemAudio.mockResolvedValue({
      options: [{ label: 'Auto', value: 'default' }],
      available: true,
      source: 'native',
    });
    coreSnapshot = makeCoreSnapshot();
    setInvokeMock();
  });

  it('projects browser-owned facts into the Rust diagnostics contract', async () => {
    useConfigStore.setState({
      config: {
        ...DEFAULT_CONFIG,
        streamingModelPath: STREAMING_SENSEVOICE_PATH,
        batchModelPath: BATCH_QWEN_PATH,
        liveVadModelPath: VAD_PATH,
        livePunctuationModelPath: '',
        voiceTypingEnabled: true,
        voiceTypingShortcut: 'Alt+V',
      },
    });
    await diagnosticsService.collectSnapshot(t);

    expect(mocks.invoke).toHaveBeenCalledWith(
      'get_diagnostics_core_snapshot',
      expect.objectContaining({
        input: expect.objectContaining({
          config: expect.objectContaining({
            streamingModelPath: STREAMING_SENSEVOICE_PATH,
            batchModelPath: BATCH_QWEN_PATH,
            vadModelPath: VAD_PATH,
            microphoneId: 'default',
          }),
          permissionState: 'prompt',
          microphoneProbe: expect.objectContaining({ available: true }),
          systemAudioProbe: expect.objectContaining({ available: true }),
          voiceTypingReadiness: expect.objectContaining({
            state: expect.any(String),
            lastErrorMessage: null,
          }),
        }),
      })
    );
    expect(JSON.stringify(mocks.invoke.mock.calls[0]?.[1])).not.toContain('liveModelConfigured');
  });

  it('builds diagnostics UI spec in TS from Rust-owned fact fields and suppresses WebView permission warnings on native probe', async () => {
    assertCoreSnapshotHasNoUiSpec(coreSnapshot);

    const snapshot = await diagnosticsService.collectSnapshot(t);
    const liveOverview = snapshot.overview.find((card) => card.id === 'live-record');
    const inputSection = snapshot.sections.find((section) => section.id === 'input-capture');
    const hardwareSection = snapshot.sections.find((section) => section.id === 'hardware');
    const runtimeSection = snapshot.sections.find(
      (section) => section.id === 'runtime-environment'
    );
    const microphoneCheck = inputSection?.checks.find((check) => check.id === 'microphone-device');
    const logDirCheck = runtimeSection?.checks.find((check) => check.id === 'log-dir');
    const decoderCheck = runtimeSection?.checks.find(
      (check) => check.id === 'builtin-audio-decoder'
    );
    const permissionCheck = inputSection?.checks.find(
      (check) => check.id === 'microphone-permission'
    );
    const gpuCheck = hardwareSection?.checks.find((check) => check.id === 'gpu-acceleration');
    const cudaCheck = hardwareSection?.checks.find((check) => check.id === 'cuda-addon');
    const livePipelineCard = snapshot.metricCards.find((card) => card.id === 'live-pipeline');

    expect(snapshot.scannedAt).toBe('2026-05-03T00:00:00.000Z');
    expect(liveOverview).toEqual(
      expect.objectContaining({
        title: 'Live Record',
        status: 'ready',
      })
    );
    expect(permissionCheck).toEqual(
      expect.objectContaining({
        status: 'ready',
        action: undefined,
      })
    );
    expect(microphoneCheck).toEqual(
      expect.objectContaining({
        title: 'Input Device',
        meta: '自动',
      })
    );
    expect(logDirCheck).toEqual(
      expect.objectContaining({
        title: 'Log Directory',
        meta: 'C:\\app\\logs',
      })
    );
    expect(decoderCheck?.status).toBe('ready');
    expect(gpuCheck?.status).toBe('ready');
    expect(cudaCheck?.status).toBe('ready');
    expect(livePipelineCard?.tiles).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ id: 'sources', value: '1' }),
        expect.objectContaining({ id: 'avoided', value: '5' }),
      ])
    );
    expect(snapshot.healthSummary.overallStatus).toBe('ready');
    expect(snapshot.pinnedIssues).toHaveLength(0);
  });

  it('surfaces WebView microphone permission warning when microphone probe falls back to browser', async () => {
    const base = makeCoreSnapshot();
    mocks.invoke.mockResolvedValueOnce({
      ...base,
      microphoneProbe: {
        ...base.microphoneProbe,
        source: 'browser',
      },
      permissionState: 'prompt',
    });

    const snapshot = await diagnosticsService.collectSnapshot(t);
    const liveOverview = snapshot.overview.find((card) => card.id === 'live-record');
    const inputSection = snapshot.sections.find((section) => section.id === 'input-capture');
    const permissionCheck = inputSection?.checks.find(
      (check) => check.id === 'microphone-permission'
    );

    expect(liveOverview).toEqual(
      expect.objectContaining({
        status: 'warning',
        action: expect.objectContaining({
          kind: 'request_microphone_permission',
          label: '请求权限',
        }),
      })
    );
    expect(permissionCheck?.status).toBe('warning');
    expect(permissionCheck?.action).toEqual(
      expect.objectContaining({
        kind: 'request_microphone_permission',
        label: '请求权限',
      })
    );
    expect(snapshot.pinnedIssues.map((item) => item.id)).toContain('microphone-permission');
  });

  it('flags missing CUDA addon when CUDA acceleration is explicitly selected', async () => {
    const base = makeCoreSnapshot();
    mocks.invoke.mockResolvedValueOnce({
      ...base,
      config: {
        ...base.config,
        gpuAcceleration: 'cuda',
      },
      hardware: {
        ...base.hardware,
        cudaAddon: {
          ...base.hardware.cudaAddon,
          isInstalled: false,
          isActive: false,
          isCompatible: false,
        },
      },
    });

    const snapshot = await diagnosticsService.collectSnapshot(t);
    const hardwareSection = snapshot.sections.find((section) => section.id === 'hardware');
    const cudaCheck = hardwareSection?.checks.find((check) => check.id === 'cuda-addon');

    expect(cudaCheck?.status).toBe('missing');
    expect(cudaCheck?.action?.kind).toBe('open_settings');
    expect(snapshot.healthSummary.issueCount).toBe(1);
  });

  it('omits the CUDA addon check on Windows when no NVIDIA GPU or addon is present', async () => {
    const base = makeCoreSnapshot();
    mocks.invoke.mockResolvedValueOnce({
      ...base,
      hardware: {
        ...base.hardware,
        gpuAvailable: false,
        gpuBackends: {
          cuda: false,
          vulkan: false,
          metal: false,
          nvidiaGpuDetected: false,
          llamaCpp: { cuda: false, vulkan: false, metal: false },
          onnx: { cuda: false, vulkan: false, metal: false },
        },
        cudaAddon: {
          ...base.hardware.cudaAddon,
          isInstalled: false,
          isActive: false,
          isCompatible: false,
        },
      },
    });

    const snapshot = await diagnosticsService.collectSnapshot(t);
    const hardwareSection = snapshot.sections.find((section) => section.id === 'hardware');

    expect(hardwareSection?.checks.some((check) => check.id === 'cuda-addon')).toBe(false);
  });

  it('keeps the Open Model Settings action on optional CUDA addon checks when an NVIDIA GPU is detected without active GPU backends', async () => {
    const base = makeCoreSnapshot();
    mocks.invoke.mockResolvedValueOnce({
      ...base,
      hardware: {
        ...base.hardware,
        gpuAvailable: false,
        gpuBackends: {
          cuda: false,
          vulkan: false,
          metal: false,
          nvidiaGpuDetected: true,
          llamaCpp: { cuda: false, vulkan: false, metal: false },
          onnx: { cuda: false, vulkan: false, metal: false },
        },
        cudaAddon: {
          ...base.hardware.cudaAddon,
          isInstalled: false,
          isActive: false,
          isCompatible: false,
        },
      },
    });

    const snapshot = await diagnosticsService.collectSnapshot(t);
    const hardwareSection = snapshot.sections.find((section) => section.id === 'hardware');
    const cudaCheck = hardwareSection?.checks.find((check) => check.id === 'cuda-addon');

    expect(cudaCheck?.status).toBe('info');
    expect(cudaCheck?.action?.kind).toBe('open_settings');
  });

  it('omits the CUDA addon check on non-x86_64 architectures without active CUDA runtime', async () => {
    const base = makeCoreSnapshot();
    mocks.invoke.mockResolvedValueOnce({
      ...base,
      hardware: {
        ...base.hardware,
        arch: 'aarch64',
        gpuAvailable: false,
        gpuBackends: {
          cuda: false,
          vulkan: false,
          metal: false,
          nvidiaGpuDetected: true,
          llamaCpp: { cuda: false, vulkan: false, metal: false },
          onnx: { cuda: false, vulkan: false, metal: false },
        },
        cudaAddon: {
          ...base.hardware.cudaAddon,
          isInstalled: false,
          isActive: false,
          isCompatible: false,
        },
      },
    });

    const snapshot = await diagnosticsService.collectSnapshot(t);
    const hardwareSection = snapshot.sections.find((section) => section.id === 'hardware');

    expect(hardwareSection?.checks.some((check) => check.id === 'cuda-addon')).toBe(false);
  });

  it('omits the CUDA addon check when CUDA is configured without an NVIDIA GPU or installed addon', async () => {
    const base = makeCoreSnapshot();
    mocks.invoke.mockResolvedValueOnce({
      ...base,
      config: {
        ...base.config,
        gpuAcceleration: 'cuda',
      },
      hardware: {
        ...base.hardware,
        gpuAvailable: false,
        gpuBackends: {
          cuda: false,
          vulkan: false,
          metal: false,
          nvidiaGpuDetected: false,
          llamaCpp: { cuda: false, vulkan: false, metal: false },
          onnx: { cuda: false, vulkan: false, metal: false },
        },
        cudaAddon: {
          ...base.hardware.cudaAddon,
          isInstalled: false,
          isActive: false,
          isCompatible: false,
        },
      },
    });

    const snapshot = await diagnosticsService.collectSnapshot(t);
    const hardwareSection = snapshot.sections.find((section) => section.id === 'hardware');
    const gpuCheck = hardwareSection?.checks.find((check) => check.id === 'gpu-acceleration');

    expect(gpuCheck?.status).toBe('warning');
    expect(hardwareSection?.checks.some((check) => check.id === 'cuda-addon')).toBe(false);
  });

  it('targets the Tools Voice Typing panel directly when Voice Typing needs setup', async () => {
    const base = makeCoreSnapshot();
    mocks.invoke.mockResolvedValueOnce({
      ...base,
      voiceTypingReadiness: {
        ...base.voiceTypingReadiness,
        state: 'needs_shortcut',
      },
    });

    const snapshot = await diagnosticsService.collectSnapshot(t);
    const runtimeSection = snapshot.sections.find(
      (section) => section.id === 'runtime-environment'
    );
    const voiceTypingCheck = runtimeSection?.checks.find((check) => check.id === 'voice-typing');

    expect(voiceTypingCheck?.action).toEqual({
      kind: 'open_tool',
      label: 'Open Voice Typing',
      toolId: 'voice_typing',
    });
  });

  it('sanitizes local user home directory paths in copied Markdown and exported JSON reports', async () => {
    const snapshot = await diagnosticsService.collectSnapshot(t);
    expect(sanitizeDiagnosticPath('C:\\Users\\alice\\AppData\\Local\\sona')).toBe(
      'C:\\Users\\<USER>\\AppData\\Local\\sona'
    );
    expect(sanitizeDiagnosticPath('/Users/alice/Library/Logs/sona')).toBe(
      '/Users/<USER>/Library/Logs/sona'
    );
    expect(sanitizeDiagnosticPath('/home/alice/.local/share/sona')).toBe(
      '/home/<USER>/.local/share/sona'
    );

    const markdown = formatDiagnosticsMarkdown(snapshot, { version: '0.10.5', channel: 'dev' });
    const json = formatDiagnosticsJson(snapshot, { version: '0.10.5', channel: 'dev' });

    expect(markdown).toContain('# Sona Diagnostics Report');
    expect(markdown).not.toContain('alice');
    expect(json).not.toContain('alice');
    expect(json).toContain('<USER>');
  });

  it('always generates English Markdown and JSON reports even when UI snapshot uses a non-English locale', async () => {
    const zhTranslate = (key: string, options?: Record<string, unknown>) => {
      const zhMap: Record<string, string> = {
        'settings.mic_auto': '自动',
        'settings.diagnostics.live_record_card': '实时录音',
        'settings.diagnostics.models_section': '模型',
        'settings.diagnostics.live_model_title': '实时录音模型',
        'settings.diagnostics.health_ready': '本地诊断检查全部通过',
        'settings.diagnostics.live_pipeline_title': '实时转录管线',
        'settings.diagnostics.live_pipeline_sources': '活跃音频源',
      };
      return zhMap[key] ?? (options?.defaultValue as string | undefined) ?? key;
    };

    const zhSnapshot = await diagnosticsService.collectSnapshot(zhTranslate);
    expect(zhSnapshot.healthSummary.headline).toBe('本地诊断检查全部通过');

    const markdown = formatDiagnosticsMarkdown(zhSnapshot, { version: '0.10.5', channel: 'dev' });
    const json = formatDiagnosticsJson(zhSnapshot, { version: '0.10.5', channel: 'dev' });

    expect(markdown).toContain('## Models');
    expect(markdown).toContain('**Live Record** [ready]');
    expect(markdown).toContain('**Live Record Model** [ready]');
    expect(markdown).toContain('**Live Transcription Pipeline**');
    expect(markdown).not.toContain('实时录音');
    expect(markdown).not.toContain('活跃音频源');
    expect(json).toContain('"headline": "All local diagnostics checks passed"');
    expect(json).not.toContain('本地诊断检查全部通过');
  });

  it('keeps batch-import overview ready when FFmpeg is optional and not installed', async () => {
    const customRuntime = {
      ffmpegPath: '',
      ffmpegExists: false,
      logDirPath: 'C:\\app\\logs',
    };
    mocks.invoke.mockResolvedValueOnce({
      ...makeCoreSnapshot(),
      runtimeEnvironment: customRuntime,
    });

    const snapshot = await diagnosticsService.collectSnapshot(t);
    const batchOverview = snapshot.overview.find((card) => card.id === 'batch-import');
    expect(batchOverview?.status).toBe('ready');
  });

  it('ignores missing custom FFmpeg path when ffmpegEnabled is false', async () => {
    const customRuntime = {
      ffmpegPath: '',
      ffmpegExists: false,
      logDirPath: 'C:\\app\\logs',
    };
    mocks.invoke.mockResolvedValueOnce({
      ...makeCoreSnapshot(),
      runtimeEnvironment: customRuntime,
      config: {
        ...makeCoreSnapshot().config,
        ffmpegEnabled: false,
        ffmpegPath: 'C:\\missing\\ffmpeg.exe',
      },
    });

    const snapshot = await diagnosticsService.collectSnapshot(t);
    const runtimeSection = snapshot.sections.find(
      (section) => section.id === 'runtime-environment'
    );
    const ffmpegCheck = runtimeSection?.checks.find((check) => check.id === 'ffmpeg');
    expect(ffmpegCheck?.status).toBe('info');
  });

  it('triggers warning when ffmpegEnabled is true and custom FFmpeg path is missing', async () => {
    const customRuntime = {
      ffmpegPath: '',
      ffmpegExists: false,
      logDirPath: 'C:\\app\\logs',
    };
    mocks.invoke.mockResolvedValueOnce({
      ...makeCoreSnapshot(),
      runtimeEnvironment: customRuntime,
      config: {
        ...makeCoreSnapshot().config,
        ffmpegEnabled: true,
        ffmpegPath: 'C:\\missing\\ffmpeg.exe',
      },
    });

    const snapshot = await diagnosticsService.collectSnapshot(t);
    const runtimeSection = snapshot.sections.find(
      (section) => section.id === 'runtime-environment'
    );
    const ffmpegCheck = runtimeSection?.checks.find((check) => check.id === 'ffmpeg');
    expect(ffmpegCheck?.status).toBe('warning');
  });

  it('reports FFmpeg info when ffmpegEnabled is false even if FFmpeg exists on disk', async () => {
    const customRuntime = {
      ffmpegPath: 'C:\\app\\ffmpeg.exe',
      ffmpegExists: true,
      logDirPath: 'C:\\app\\logs',
    };
    mocks.invoke.mockResolvedValueOnce({
      ...makeCoreSnapshot(),
      runtimeEnvironment: customRuntime,
      config: {
        ...makeCoreSnapshot().config,
        ffmpegEnabled: false,
        ffmpegPath: '',
      },
    });

    const snapshot = await diagnosticsService.collectSnapshot(t);
    const runtimeSection = snapshot.sections.find(
      (section) => section.id === 'runtime-environment'
    );
    const ffmpegCheck = runtimeSection?.checks.find((check) => check.id === 'ffmpeg');
    expect(ffmpegCheck?.status).toBe('info');
  });

  it('reports FFmpeg ready when ffmpegEnabled is true and FFmpeg exists on disk', async () => {
    const customRuntime = {
      ffmpegPath: 'C:\\app\\ffmpeg.exe',
      ffmpegExists: true,
      logDirPath: 'C:\\app\\logs',
    };
    mocks.invoke.mockResolvedValueOnce({
      ...makeCoreSnapshot(),
      runtimeEnvironment: customRuntime,
      config: {
        ...makeCoreSnapshot().config,
        ffmpegEnabled: true,
        ffmpegPath: '',
      },
    });

    const snapshot = await diagnosticsService.collectSnapshot(t);
    const runtimeSection = snapshot.sections.find(
      (section) => section.id === 'runtime-environment'
    );
    const ffmpegCheck = runtimeSection?.checks.find((check) => check.id === 'ffmpeg');
    expect(ffmpegCheck?.status).toBe('ready');
  });

  it('reports FFmpeg missing message when ffmpegEnabled is true but FFmpeg is not installed on disk', async () => {
    const customRuntime = {
      ffmpegPath: '',
      ffmpegExists: false,
      logDirPath: 'C:\\app\\logs',
    };
    mocks.invoke.mockResolvedValueOnce({
      ...makeCoreSnapshot(),
      runtimeEnvironment: customRuntime,
      config: {
        ...makeCoreSnapshot().config,
        ffmpegEnabled: true,
        ffmpegPath: '',
      },
    });

    const snapshot = await diagnosticsService.collectSnapshot(t);
    const runtimeSection = snapshot.sections.find(
      (section) => section.id === 'runtime-environment'
    );
    const ffmpegCheck = runtimeSection?.checks.find((check) => check.id === 'ffmpeg');
    expect(ffmpegCheck?.status).toBe('info');
    expect(ffmpegCheck?.description).toBe(
      'FFmpeg is not installed (optional). Built-in decoder is active.'
    );
  });

  it('builds host process memory overview and per-model cards when modelMemory is populated', async () => {
    mocks.invoke.mockResolvedValueOnce({
      ...makeCoreSnapshot(),
      modelMemory: {
        sampledAtMs: 1000,
        process: {
          privateCommitMb: 180.0,
          residentWorkingSetMb: 920.0,
          processVramMb: 1024.0,
          processVramSharedMb: 64.0,
          vramSource: 'dxgi',
          vramScope: 'process',
          deviceGlobalVramMb: null,
          gpuAdapters: [
            {
              name: 'RTX 4070',
              dedicatedUsedMb: 1024.0,
              sharedUsedMb: 64.0,
              budgetMb: 12288.0,
              source: 'dxgi',
            },
          ],
        },
        trackedModelRamMb: 700.0,
        trackedModelVramMb: 1024.0,
        hostRuntimeRamMb: 220.0,
        loadedModels: [
          {
            id: 'pool_llm:model.gguf:99',
            family: 'local_llm',
            displayName: 'Qwen3.5-4B-Q4_K_M.gguf',
            modelPath: 'C:\\models\\Qwen3.5-4B-Q4_K_M.gguf',
            executionProvider: 'gpu',
            usesMmap: true,
            fileSizeMb: 2400.0,
            ramDeltaMb: 700.0,
            vramDeltaMb: 1024.0,
            estimatedRamMb: 700.0,
            estimatedVramMb: 1024.0,
            attributionConfidence: 'exact_delta',
            activeLeases: 1,
            loadedAtMs: 900,
            lastUsedAtMs: 950,
          },
        ],
      },
    });

    const snapshot = await diagnosticsService.collectSnapshot(t);
    const processCard = snapshot.metricCards.find((card) => card.id === 'process-memory-overview');
    const llmCard = snapshot.metricCards.find(
      (card) => card.id === 'loaded-model-pool_llm:model.gguf:99'
    );

    expect(processCard?.status).toBe('ready');
    expect(processCard?.tiles).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ id: 'working-set', value: '920.0 MB' }),
        expect.objectContaining({ id: 'private-commit', value: '180.0 MB' }),
        expect.objectContaining({ id: 'process-vram', value: '1024.0 MB' }),
        expect.objectContaining({ id: 'loaded-models', value: '1' }),
      ])
    );
    expect(llmCard?.title).toBe('Qwen3.5-4B-Q4_K_M.gguf');
    expect(llmCard?.tiles).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ id: 'ram', value: '700.0 MB' }),
        expect.objectContaining({ id: 'vram', value: '1024.0 MB' }),
      ])
    );

    const markdown = formatDiagnosticsMarkdown(snapshot, { version: '0.10.5', channel: 'dev' });
    expect(markdown).toContain('RTX 4070: 1024.0 MB');
    expect(sanitizeDiagnosticPath('C:/Users/alice/AppData/Local/sona')).toBe(
      'C:/Users/<USER>/AppData/Local/sona'
    );
  });

  it('aligns batch-import overview action and target section with built-in decoder warnings', async () => {
    const base = makeCoreSnapshot();
    mocks.invoke.mockResolvedValueOnce({
      ...base,
      runtimeEnvironment: {
        ...base.runtimeEnvironment,
        builtinAudioDecoderReady: false,
      },
    });

    const snapshot = await diagnosticsService.collectSnapshot(t);
    const batchOverview = snapshot.overview.find((card) => card.id === 'batch-import');
    expect(batchOverview?.status).toBe('warning');
    expect(batchOverview?.targetSectionId).toBe('runtime-environment');
    expect(batchOverview?.action).toEqual(
      expect.objectContaining({
        kind: 'open_settings',
        settingsTab: 'microphone',
      })
    );
  });

  it('warns when gpuAcceleration=cuda is selected on a Vulkan-only host despite gpuAvailable=true', async () => {
    const base = makeCoreSnapshot();
    mocks.invoke.mockResolvedValueOnce({
      ...base,
      config: {
        ...base.config,
        gpuAcceleration: 'cuda',
      },
      hardware: {
        ...base.hardware,
        gpuAvailable: true,
        gpuBackends: {
          cuda: false,
          vulkan: true,
          metal: false,
          llamaCpp: { cuda: false, vulkan: true, metal: false },
          onnx: { cuda: false, vulkan: false, metal: false },
        },
      },
    });

    const snapshot = await diagnosticsService.collectSnapshot(t);
    const gpuSection = snapshot.sections.find((section) => section.id === 'hardware');
    const gpuCheck = gpuSection?.checks.find((item) => item.id === 'gpu-acceleration');
    expect(gpuCheck?.status).toBe('warning');
  });

  it('clarifies when Vulkan mode accelerates llama.cpp while ONNX runs on CPU', async () => {
    const base = makeCoreSnapshot();
    mocks.invoke.mockResolvedValueOnce({
      ...base,
      config: {
        ...base.config,
        gpuAcceleration: 'vulkan',
      },
      hardware: {
        ...base.hardware,
        gpuAvailable: true,
        gpuBackends: {
          cuda: false,
          vulkan: true,
          metal: false,
          llamaCpp: { cuda: false, vulkan: true, metal: false },
          onnx: { cuda: false, vulkan: false, metal: false },
        },
      },
    });

    const snapshot = await diagnosticsService.collectSnapshot(t);
    const gpuSection = snapshot.sections.find((section) => section.id === 'hardware');
    const gpuCheck = gpuSection?.checks.find((item) => item.id === 'gpu-acceleration');
    expect(gpuCheck?.status).toBe('ready');
    expect(gpuCheck?.description).toContain('GGUF/llama.cpp');
  });

  it('surfaces the structured Vulkan unavailability reason in diagnostics for explicit and auto modes', async () => {
    const base = makeCoreSnapshot();
    mocks.invoke.mockResolvedValueOnce({
      ...base,
      config: {
        ...base.config,
        gpuAcceleration: 'vulkan',
      },
      hardware: {
        ...base.hardware,
        gpuAvailable: false,
        gpuBackends: {
          cuda: false,
          vulkan: false,
          metal: false,
          nvidiaGpuDetected: false,
          vulkanUnavailableReason: 'loader_too_old',
          llamaCpp: { cuda: false, vulkan: false, metal: false },
          onnx: { cuda: false, vulkan: false, metal: false },
        },
      },
    });

    const explicitSnapshot = await diagnosticsService.collectSnapshot(t);
    const explicitGpuCheck = explicitSnapshot.sections
      .find((section) => section.id === 'hardware')
      ?.checks.find((item) => item.id === 'gpu-acceleration');
    expect(explicitGpuCheck?.status).toBe('warning');
    expect(explicitGpuCheck?.description).toContain('Vulkan 1.2+');
    expect(explicitGpuCheck?.description).toContain('fall back to CPU');
    expect(explicitGpuCheck?.meta).not.toContain('Vulkan:');

    mocks.invoke.mockResolvedValueOnce({
      ...base,
      config: {
        ...base.config,
        gpuAcceleration: 'cuda',
      },
      hardware: {
        ...base.hardware,
        gpuAvailable: false,
        gpuBackends: {
          cuda: false,
          vulkan: false,
          metal: false,
          nvidiaGpuDetected: false,
          vulkanUnavailableReason: 'loader_too_old',
          llamaCpp: { cuda: false, vulkan: false, metal: false },
          onnx: { cuda: false, vulkan: false, metal: false },
        },
      },
    });

    const cudaSnapshot = await diagnosticsService.collectSnapshot(t);
    const cudaGpuCheck = cudaSnapshot.sections
      .find((section) => section.id === 'hardware')
      ?.checks.find((item) => item.id === 'gpu-acceleration');
    expect(cudaGpuCheck?.status).toBe('warning');
    expect(cudaGpuCheck?.meta).not.toContain('Vulkan:');

    mocks.invoke.mockResolvedValueOnce({
      ...base,
      config: {
        ...base.config,
        gpuAcceleration: 'auto',
      },
      hardware: {
        ...base.hardware,
        gpuAvailable: false,
        gpuBackends: {
          cuda: false,
          vulkan: false,
          metal: false,
          nvidiaGpuDetected: false,
          vulkanUnavailableReason: 'probe_crashed',
          llamaCpp: { cuda: false, vulkan: false, metal: false },
          onnx: { cuda: false, vulkan: false, metal: false },
        },
      },
    });

    const autoSnapshot = await diagnosticsService.collectSnapshot(t);
    const autoGpuCheck = autoSnapshot.sections
      .find((section) => section.id === 'hardware')
      ?.checks.find((item) => item.id === 'gpu-acceleration');
    expect(autoGpuCheck?.status).toBe('info');
    expect(autoGpuCheck?.description).toContain('crashed');
    expect(autoGpuCheck?.meta).not.toContain('Vulkan:');
  });
});
