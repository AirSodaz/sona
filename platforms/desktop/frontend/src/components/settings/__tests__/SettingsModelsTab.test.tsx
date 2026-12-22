import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { CudaAddonInspection } from '../../../bindings';
import { ModelManagerContext } from '../../../hooks/useModelManager';
import { cudaAddonService } from '../../../services/cudaAddonService';
import { useConfigStore } from '../../../stores/configStore';
import { useDialogStore } from '../../../stores/dialogStore';
import { setTestConfig } from '../../../test-utils/configTestUtils';
import { SettingsModelsTab } from '../SettingsModelsTab';
import { SettingsNavigationProvider } from '../SettingsNavigationContext';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: { defaultValue?: string } & Record<string, unknown>) => {
      if (typeof options?.defaultValue === 'string') {
        return options.defaultValue.replace(/\{\{(\w+)\}\}/g, (_: string, variable: string) =>
          String(options?.[variable] ?? '')
        );
      }
      return key;
    },
  }),
  initReactI18next: {
    type: '3rdParty',
    init: () => undefined,
  },
}));

vi.mock('../ModelCard', () => ({
  ModelCard: ({
    models,
    actionsDisabled,
  }: {
    models: Array<{ id: string; name: string }>;
    actionsDisabled?: boolean;
  }) => (
    <div data-testid={`model-card-${models[0].id}`}>
      {models[0].name}
      <button type="button" disabled={actionsDisabled}>
        model-action
      </button>
    </div>
  ),
}));

vi.mock('../../../services/modelService', () => ({
  PRESET_MODELS: [],
  PRESET_MODELS_MAP: new Map(),
  modelService: {
    getModelPath: vi.fn(async (id: string) => `/models/${id}`),
    getModelRules: vi.fn(() => ({ requiresVad: false, requiresPunctuation: false })),
  },
}));

vi.mock('../../../services/cudaAddonService', () => ({
  cudaAddonService: {
    getStatus: vi.fn(async () => ({
      isInstalled: false,
      isActive: false,
      isCompatible: false,
      path: '/runtimes/cuda',
      missingFiles: ['cudart64_12.dll'],
      validationError: null,
      version: null,
      cudaVersion: null,
      llamaCppRef: null,
      sherpaOnnxVersion: null,
      requiredLlamaCppRef: 'b11429',
      requiredSherpaOnnxVersion: '2.0.4',
      requiredVersion: '0.3.0',
      requiredCudaVersion: '12.4',
      downloadUrl: 'https://example.com/cuda-addon.tar.gz',
      expectedSha256: 'a'.repeat(64),
      updateAvailable: true,
      updateCheckError: null,
    })),
    getGpuCapabilities: vi.fn(async () => ({
      os: 'windows',
      arch: 'x86_64',
      backends: {
        cuda: false,
        vulkan: true,
        metal: false,
        nvidiaGpuDetected: true,
        llamaCpp: { cuda: false, vulkan: true, metal: false },
        onnx: { cuda: false, vulkan: false, metal: false },
      },
    })),
    activate: vi.fn(async () => ({
      isInstalled: true,
      isActive: true,
      isCompatible: true,
      path: '/runtimes/cuda',
      missingFiles: [],
      validationError: null,
      version: '0.3.0',
      cudaVersion: '12.4',
      llamaCppRef: 'b11429',
      sherpaOnnxVersion: '2.0.4',
      requiredLlamaCppRef: 'b11429',
      requiredSherpaOnnxVersion: '2.0.4',
      requiredVersion: '0.3.0',
      requiredCudaVersion: '12.4',
      downloadUrl: 'https://example.com/cuda-addon.tar.gz',
      expectedSha256: 'a'.repeat(64),
      updateAvailable: false,
      updateCheckError: null,
    })),
    uninstall: vi.fn(async () => ({
      removed: true,
      restartRequired: false,
    })),
    downloadAndInstall: vi.fn(async () => ({
      isInstalled: true,
      isActive: true,
      isCompatible: true,
      path: '/runtimes/cuda',
      missingFiles: [],
      validationError: null,
      version: '0.3.0',
      cudaVersion: '12.4',
      llamaCppRef: 'b11429',
      sherpaOnnxVersion: '2.0.4',
      requiredLlamaCppRef: 'b11429',
      requiredSherpaOnnxVersion: '2.0.4',
      requiredVersion: '0.3.0',
      requiredCudaVersion: '12.4',
      downloadUrl: 'https://example.com/cuda-addon.tar.gz',
      expectedSha256: 'a'.repeat(64),
      updateAvailable: false,
      updateCheckError: null,
    })),
    cancelDownload: vi.fn(async () => {}),
  },
}));

const speakerSegmentationModelBase = {
  id: 'sherpa-onnx-pyannote-segmentation-3-0',
  name: 'Pyannote 3.0',
  description: 'settings.descriptions.speaker_segmentation',
  url: 'https://example.com/seg.tar.bz2',
  type: 'speaker-segmentation',
  language: 'multi',
  size: '6.64 MB',
  engine: 'sherpa-onnx',
  rules: { requiresVad: false, requiresPunctuation: false },
  installPath: '/models/sherpa-onnx-pyannote-segmentation-3-0',
  downloadPath: '/models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2',
};
const speakerEmbeddingModelBase = {
  id: '3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx',
  name: '3DSpeaker CAMPPlus',
  description: 'settings.descriptions.speaker_embedding',
  url: 'https://example.com/embed.onnx',
  type: 'speaker-embedding',
  language: 'zh,en',
  size: '27 MB',
  isArchive: false,
  filename: '3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx',
  engine: 'sherpa-onnx',
  rules: { requiresVad: false, requiresPunctuation: false },
  installPath: '/models/3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx',
  downloadPath: '/models/3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx',
};
const alignmentModelBase = {
  id: 'mms-300m-ctc-alignment',
  name: 'MMS 300M Alignment',
  description: 'settings.descriptions.alignment',
  url: 'https://example.com/align.tar.bz2',
  type: 'alignment',
  language: 'multi',
  size: '600 MB',
  engine: 'sherpa-onnx',
  rules: { requiresVad: false, requiresPunctuation: false },
  installPath: '/models/mms-300m-ctc-alignment',
  downloadPath: '/models/mms-300m-ctc-alignment.tar.bz2',
};

function buildModelCatalog(installedModels: Set<string>) {
  const speakerSegmentationModel = {
    ...speakerSegmentationModelBase,
    isInstalled: installedModels.has(speakerSegmentationModelBase.id),
  };
  const speakerEmbeddingModel = {
    ...speakerEmbeddingModelBase,
    isInstalled: installedModels.has(speakerEmbeddingModelBase.id),
  };
  const alignmentModel = {
    ...alignmentModelBase,
    isInstalled: installedModels.has(alignmentModelBase.id),
  };

  return {
    modelsDir: '/models',
    models: [speakerSegmentationModel, speakerEmbeddingModel],
    sections: [
      {
        type: 'speaker-segmentation',
        groups: [
          {
            key: 'sherpa-onnx-pyannote-segmentation-3-0',
            models: [speakerSegmentationModel],
          },
        ],
      },
      {
        type: 'speaker-embedding',
        groups: [
          {
            key: '3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx',
            models: [speakerEmbeddingModel],
          },
        ],
      },
    ],
    selectionOptions: {
      streaming: [],
      batch: [],
      speakerSegmentation: [
        {
          id: speakerSegmentationModel.id,
          label: speakerSegmentationModel.name,
          installPath: speakerSegmentationModel.installPath,
          isInstalled: speakerSegmentationModel.isInstalled,
        },
      ],
      speakerEmbedding: [
        {
          id: speakerEmbeddingModel.id,
          label: speakerEmbeddingModel.name,
          installPath: speakerEmbeddingModel.installPath,
          isInstalled: speakerEmbeddingModel.isInstalled,
        },
      ],
      alignment: [
        {
          id: alignmentModel.id,
          label: alignmentModel.name,
          installPath: alignmentModel.installPath,
          isInstalled: alignmentModel.isInstalled,
        },
      ],
    },
    modelPathById: {
      [speakerSegmentationModel.id]: speakerSegmentationModel.installPath,
      [speakerEmbeddingModel.id]: speakerEmbeddingModel.installPath,
      [alignmentModel.id]: alignmentModel.installPath,
    },
    modelIdByNormalizedPath: {
      [speakerSegmentationModel.installPath.toLowerCase()]: speakerSegmentationModel.id,
      [speakerEmbeddingModel.installPath.toLowerCase()]: speakerEmbeddingModel.id,
      [alignmentModel.installPath.toLowerCase()]: alignmentModel.id,
    },
    pathMatchTokens: [
      {
        id: speakerSegmentationModel.id,
        token: speakerSegmentationModel.id.toLowerCase(),
      },
      {
        id: speakerEmbeddingModel.id,
        token: speakerEmbeddingModel.id.toLowerCase(),
      },
      {
        id: alignmentModel.id,
        token: alignmentModel.id.toLowerCase(),
      },
    ],
    dependencyRequestsByModelId: {},
    restoreDefaults: {
      punctuationModelPath: '',
      speakerSegmentationModelPath: '',
      speakerEmbeddingModelPath: '',
      enableITN: true,
      batchVadEnabled: true,
      vadBufferSize: 5,
      maxConcurrent: 2,
    },
  };
}

function renderTab(installedModels: Set<string>, managerOverrides: Record<string, unknown> = {}) {
  function Harness() {
    const config = useConfigStore((state) => state.config);
    const managerValue = {
      deletingId: null,
      downloads: {},
      installedModels,
      modelCatalog: buildModelCatalog(installedModels),
      selectedModelIds: {
        streaming: null,
        batch: null,
        liveSpeakerSegmentation: config.liveSpeakerSegmentationModelPath
          ? speakerSegmentationModelBase.id
          : null,
        batchSpeakerSegmentation: config.batchSpeakerSegmentationModelPath
          ? speakerSegmentationModelBase.id
          : null,
        liveSpeakerEmbedding: config.liveSpeakerEmbeddingModelPath
          ? speakerEmbeddingModelBase.id
          : null,
        batchSpeakerEmbedding: config.batchSpeakerEmbeddingModelPath
          ? speakerEmbeddingModelBase.id
          : null,
        livePunctuation: null,
        batchPunctuation: null,
        liveVad: null,
        batchVad: null,
        liveAlignment: config.liveAlignmentModelPath ? alignmentModelBase.id : null,
        batchAlignment: config.batchAlignmentModelPath ? alignmentModelBase.id : null,
      },
      catalogLoadState: 'ready',
      catalogLoadError: null,
      handleDelete: vi.fn(),
      handleDownload: vi.fn(),
      handleCancelDownload: vi.fn(),
      handleLoad: vi.fn(),
      restoreDefaultModelSettings: () => {
        useConfigStore.getState().setConfig({
          batchVadEnabled: true,
          livePunctuationModelPath: '',
          batchPunctuationModelPath: '',
          liveSpeakerSegmentationModelPath: '',
          batchSpeakerSegmentationModelPath: '',
          liveSpeakerEmbeddingModelPath: '',
          batchSpeakerEmbeddingModelPath: '',
          enableITN: true,
          liveVadBufferSize: 5,
          batchVadBufferSize: 5,
          maxConcurrent: 2,
        });
      },
      ...managerOverrides,
    } as any;

    return (
      <ModelManagerContext.Provider value={managerValue}>
        <SettingsNavigationProvider value={{ activeTab: 'models', navigateToTab: vi.fn() }}>
          <SettingsModelsTab />
        </SettingsNavigationProvider>
      </ModelManagerContext.Provider>
    );
  }

  return render(<Harness />);
}

async function activateBatchScenarioAndExpandAdvanced() {
  fireEvent.click(screen.getByRole('tab', { name: 'Batch Import' }));

  const advancedHeader = await screen.findByRole('button', { name: /Advanced Settings/i });
  const expanded = advancedHeader.getAttribute('aria-expanded') === 'true';
  if (!expanded) {
    fireEvent.click(advancedHeader);
  }
}

function cudaAddonInspection(overrides: Partial<CudaAddonInspection> = {}): CudaAddonInspection {
  return {
    isInstalled: false,
    isActive: false,
    isCompatible: false,
    path: '/runtimes/cuda',
    missingFiles: [],
    validationError: null,
    version: null,
    cudaVersion: null,
    llamaCppRef: null,
    sherpaOnnxVersion: null,
    requiredLlamaCppRef: 'b11429',
    requiredSherpaOnnxVersion: '2.0.4',
    requiredVersion: '0.3.0',
    requiredCudaVersion: '12.4',
    downloadUrl: 'https://example.com/cuda-addon.tar.gz',
    expectedSha256: 'a'.repeat(64),
    updateAvailable: true,
    updateCheckError: null,
    ...overrides,
  };
}

describe('SettingsModelsTab speaker model selections', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    setTestConfig({
      liveSpeakerSegmentationModelPath: '',
      liveSpeakerEmbeddingModelPath: '',
      batchSpeakerSegmentationModelPath: '',
      batchSpeakerEmbeddingModelPath: '',
      batchVadEnabled: true,
    });
  });

  it('toggles the batch VAD setting from the advanced section of the batch scenario', async () => {
    renderTab(new Set());

    await activateBatchScenarioAndExpandAdvanced();

    screen.getByText('settings.batch_vad_enabled');
    screen.getByText('settings.batch_vad_enabled_hint');

    const row = screen.getByText('settings.batch_vad_enabled').closest('.settings-item-container');
    expect(row).not.toBeNull();
    const batchVadSwitch = within(row as HTMLElement).getByRole('switch');
    expect(batchVadSwitch.getAttribute('aria-checked')).toBe('true');

    fireEvent.click(batchVadSwitch);

    await waitFor(() => {
      expect(useConfigStore.getState().config.batchVadEnabled).toBe(false);
      expect(batchVadSwitch.getAttribute('aria-checked')).toBe('false');
    });
  });

  it('hides the batch VAD toggle on the live scenario', async () => {
    renderTab(new Set());
    await screen.findByRole('button', { name: /Advanced Settings/i });
    const advancedHeader = screen.getByRole('button', { name: /Advanced Settings/i });
    if (advancedHeader.getAttribute('aria-expanded') !== 'true') {
      fireEvent.click(advancedHeader);
    }

    expect(screen.queryByText('settings.batch_vad_enabled')).toBeNull();
  });

  it('restores batch VAD setting to true when restoring default settings', async () => {
    setTestConfig({
      batchVadEnabled: false,
    });

    renderTab(new Set());

    await activateBatchScenarioAndExpandAdvanced();

    const row = screen.getByText('settings.batch_vad_enabled').closest('.settings-item-container');
    const batchVadSwitch = within(row as HTMLElement).getByRole('switch');
    expect(batchVadSwitch.getAttribute('aria-checked')).toBe('false');

    const restoreButton = screen.getByText('settings.restore_defaults');
    fireEvent.click(restoreButton);

    await waitFor(() => {
      expect(useConfigStore.getState().config.batchVadEnabled).toBe(true);
      expect(batchVadSwitch.getAttribute('aria-checked')).toBe('true');
    });
  });

  it('forces batch VAD switch on and disables it when FunASR Nano is selected for batch', async () => {
    setTestConfig({
      batchVadEnabled: false,
      asr: {
        selections: {
          live: { engine: 'local', modelPath: '', mode: 'streaming' },
          batch: {
            engine: 'local',
            modelPath: 'C:/models/sherpa-onnx-funasr-nano-int8-2025-12-30',
            modelId: 'sherpa-onnx-funasr-nano-int8-2025-12-30',
            mode: 'batch',
          },
        },
      } as any,
    });

    renderTab(new Set());
    await activateBatchScenarioAndExpandAdvanced();

    screen.getByText('settings.batch_vad_enabled');
    screen.getByText('settings.batch_vad_forced_hint');

    const row = screen.getByText('settings.batch_vad_enabled').closest('.settings-item-container');
    const batchVadSwitch = within(row as HTMLElement).getByRole('switch');
    expect(batchVadSwitch.getAttribute('aria-checked')).toBe('true');
    expect(batchVadSwitch.getAttribute('aria-disabled')).toBe('true');
    expect(batchVadSwitch.className).toContain('disabled');
  });

  it('forces batch VAD switch on and disables it for non-exempt models like SenseVoice', async () => {
    setTestConfig({
      batchVadEnabled: false,
      asr: {
        selections: {
          live: { engine: 'local', modelPath: '', mode: 'streaming' },
          batch: {
            engine: 'local',
            modelPath: 'C:/models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17',
            modelId: 'sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17',
            mode: 'batch',
          },
        },
      } as any,
    });

    renderTab(new Set());
    await activateBatchScenarioAndExpandAdvanced();

    screen.getByText('settings.batch_vad_enabled');
    screen.getByText('settings.batch_vad_forced_hint');

    const row = screen.getByText('settings.batch_vad_enabled').closest('.settings-item-container');
    const batchVadSwitch = within(row as HTMLElement).getByRole('switch');
    expect(batchVadSwitch.getAttribute('aria-checked')).toBe('true');
    expect(batchVadSwitch.getAttribute('aria-disabled')).toBe('true');
  });

  it('allows toggling batch VAD for exempt models like Qwen3 ASR and Parakeet TDT', async () => {
    setTestConfig({
      batchVadEnabled: true,
      asr: {
        selections: {
          live: { engine: 'local', modelPath: '', mode: 'streaming' },
          batch: {
            engine: 'local',
            modelPath: 'C:/models/qwen3-asr-0.6b-q8-gguf',
            modelId: 'qwen3-asr-0.6b-q8-gguf',
            mode: 'batch',
          },
        },
      } as any,
    });

    renderTab(new Set());
    await activateBatchScenarioAndExpandAdvanced();

    screen.getByText('settings.batch_vad_enabled');
    screen.getByText('settings.batch_vad_enabled_hint');

    const row = screen.getByText('settings.batch_vad_enabled').closest('.settings-item-container');
    const batchVadSwitch = within(row as HTMLElement).getByRole('switch');
    expect(batchVadSwitch.getAttribute('aria-checked')).toBe('true');
    expect(batchVadSwitch.getAttribute('aria-disabled')).toBe('false');

    fireEvent.click(batchVadSwitch);

    await waitFor(() => {
      expect(useConfigStore.getState().config.batchVadEnabled).toBe(false);
      expect(batchVadSwitch.getAttribute('aria-checked')).toBe('false');
    });
  });

  it('shows Off for both speaker dropdowns even when no speaker models are installed and switch is on', async () => {
    setTestConfig({
      liveSpeakerDiarizationEnabled: true,
    });
    renderTab(new Set());
    await waitFor(() => {
      expect(
        screen.getByRole('button', { name: 'Speaker Segmentation Model' }).textContent
      ).toContain('Off');
      expect(screen.getByRole('button', { name: 'Speaker Embedding Model' }).textContent).toContain(
        'Off'
      );
    });

    // Expand accordions to mount ModelCards
    const segAccordion = await screen.findByRole('button', { name: /Speaker Segmentation Models/ });
    fireEvent.click(segAccordion);

    const embedAccordion = await screen.findByRole('button', { name: /Speaker Embedding Models/ });
    fireEvent.click(embedAccordion);

    expect(
      screen.getByTestId('model-card-sherpa-onnx-pyannote-segmentation-3-0').textContent
    ).toContain('Pyannote 3.0');
    expect(
      screen.getByTestId('model-card-3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx')
        .textContent
    ).toContain('3DSpeaker CAMPPlus');

    fireEvent.click(screen.getByRole('button', { name: 'Speaker Segmentation Model' }));
    expect(screen.getAllByRole('option').map((option) => option.textContent)).toEqual(['Off']);
  });

  it('keeps the page usable while local model catalog status is loading', async () => {
    setTestConfig({
      asr: {
        providers: {
          online: {
            'volcengine-doubao': {
              apiKey: 'test-api-key',
              streamingEndpoint: 'test-endpoint',
              streamingResourceId: 'test-resource-id',
              batchEndpoint: 'test-batch-endpoint',
              batchResourceId: 'test-batch-resource',
            },
          },
        },
      },
      batchVadEnabled: true,
    } as any);

    renderTab(new Set(), {
      catalogLoadState: 'loading',
    });

    screen.getByText('Checking local models...');
    expect(
      (screen.getByRole('button', { name: 'settings.select_streaming_model' }) as HTMLButtonElement)
        .disabled
    ).toBe(true);
    expect((screen.getByLabelText('settings.restore_defaults') as HTMLButtonElement).disabled).toBe(
      true
    );
    expect(screen.queryByTestId('model-card-sherpa-onnx-pyannote-segmentation-3-0')).toBeNull();
    expect(screen.queryByRole('button', { name: /Speaker Segmentation Models/ })).toBeNull();
    expect(screen.queryByTestId('model-card-sherpa-onnx-pyannote-segmentation-3-0')).toBeNull();

    // Expand the Volcengine cloud ASR provider card to reveal its config fields
    fireEvent.click(screen.getByRole('button', { name: /Volcengine/i }));
    const apiKeyInput = screen.getByPlaceholderText('X-Api-Key') as HTMLInputElement;
    expect(apiKeyInput.disabled).toBe(false);

    await activateBatchScenarioAndExpandAdvanced();

    const row = screen.getByText('settings.batch_vad_enabled').closest('.settings-item-container');
    const batchVadSwitch = within(row as HTMLElement).getByRole('switch');
    fireEvent.click(batchVadSwitch);

    await waitFor(() => {
      expect(useConfigStore.getState().config.batchVadEnabled).toBe(false);
    });
  });

  it('mounts local model cards and enables local actions after the catalog is ready', async () => {
    renderTab(
      new Set([
        'sherpa-onnx-pyannote-segmentation-3-0',
        '3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx',
      ])
    );

    expect(
      (screen.getByRole('button', { name: 'settings.select_streaming_model' }) as HTMLButtonElement)
        .disabled
    ).toBe(false);
    expect((screen.getByLabelText('settings.restore_defaults') as HTMLButtonElement).disabled).toBe(
      false
    );
    expect(screen.queryByTestId('model-card-sherpa-onnx-pyannote-segmentation-3-0')).toBeNull();
    expect(screen.queryByRole('button', { name: /Speaker Segmentation Models/ })).toBeNull();

    await waitFor(() => {
      screen.getByRole('button', { name: /Speaker Segmentation Models/ });
    });
    fireEvent.click(screen.getByRole('button', { name: /Speaker Segmentation Models/ }));
    expect(
      screen.getByTestId('model-card-sherpa-onnx-pyannote-segmentation-3-0').textContent
    ).toContain('Pyannote 3.0');
    expect(
      (
        within(screen.getByTestId('model-card-sherpa-onnx-pyannote-segmentation-3-0')).getByRole(
          'button',
          { name: 'model-action' }
        ) as HTMLButtonElement
      ).disabled
    ).toBe(false);
  });

  it('clears selected speaker model paths when Off is chosen', async () => {
    setTestConfig({
      liveSpeakerDiarizationEnabled: true,
      liveSpeakerSegmentationModelPath: '/models/sherpa-onnx-pyannote-segmentation-3-0',
      liveSpeakerEmbeddingModelPath:
        '/models/3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx',
    });

    renderTab(
      new Set([
        'sherpa-onnx-pyannote-segmentation-3-0',
        '3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx',
      ])
    );

    await waitFor(() => {
      expect(
        screen.getByRole('button', { name: 'Speaker Segmentation Model' }).textContent
      ).toContain('Pyannote 3.0');
      expect(screen.getByRole('button', { name: 'Speaker Embedding Model' }).textContent).toContain(
        '3DSpeaker CAMPPlus'
      );
    });

    fireEvent.click(screen.getByRole('button', { name: 'Speaker Segmentation Model' }));
    fireEvent.click(screen.getByRole('option', { name: 'Off' }));

    fireEvent.click(screen.getByRole('button', { name: 'Speaker Embedding Model' }));
    fireEvent.click(screen.getByRole('option', { name: 'Off' }));

    await waitFor(() => {
      expect(useConfigStore.getState().config.liveSpeakerSegmentationModelPath).toBe('');
      expect(useConfigStore.getState().config.liveSpeakerEmbeddingModelPath).toBe('');
      expect(
        screen.getByRole('button', { name: 'Speaker Segmentation Model' }).textContent
      ).toContain('Off');
      expect(screen.getByRole('button', { name: 'Speaker Embedding Model' }).textContent).toContain(
        'Off'
      );
    });
  });

  it('renders speaker diarization panel and updates separation sensitivity when active', async () => {
    setTestConfig({
      liveSpeakerDiarizationEnabled: true,
      liveSpeakerEmbeddingModelPath:
        '/models/3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx',
      speakerDiarizationSensitivity: 'balanced',
    });

    renderTab(new Set(['3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx']));

    await waitFor(() => {
      expect(screen.getByText('Speaker Diarization & Recognition')).toBeDefined();
      expect(screen.getByText('Enabled')).toBeDefined();
    });

    const manageBtn = screen.getByRole('button', { name: 'Manage Voiceprints' });
    expect(manageBtn.getAttribute('title')).toBeNull();
    fireEvent.focus(manageBtn);
    expect(screen.getByRole('tooltip').textContent).toBe('Manage Voiceprints');
    expect(screen.getByRole('tooltip').getAttribute('data-placement')).toBe('top');
    fireEvent.blur(manageBtn);

    const permissiveBtn = screen.getByRole('radio', { name: 'Permissive' });
    const balancedBtn = screen.getByRole('radio', { name: 'Balanced' });
    const strictBtn = screen.getByRole('radio', { name: 'Strict' });

    expect(permissiveBtn.getAttribute('title')).toBeNull();
    fireEvent.focus(permissiveBtn);
    expect(screen.getByRole('tooltip').textContent).toBe('Tends to merge similar voices');
    expect(screen.getByRole('tooltip').getAttribute('data-placement')).toBe('top');
    fireEvent.blur(permissiveBtn);

    expect(balancedBtn.getAttribute('title')).toBeNull();
    fireEvent.focus(balancedBtn);
    expect(screen.getByRole('tooltip').textContent).toBe('Recommended model baseline');
    expect(screen.getByRole('tooltip').getAttribute('data-placement')).toBe('top');
    fireEvent.blur(balancedBtn);

    expect(strictBtn.getAttribute('title')).toBeNull();
    fireEvent.focus(strictBtn);
    expect(screen.getByRole('tooltip').textContent).toBe('Differentiates close speakers');
    expect(screen.getByRole('tooltip').getAttribute('data-placement')).toBe('top');
    fireEvent.blur(strictBtn);

    // Ensure the caption below is hidden/removed
    expect(document.querySelector('.settings-sensitivity-caption')).toBeNull();

    expect((strictBtn as HTMLButtonElement).disabled).toBe(false);
    expect(strictBtn.getAttribute('aria-checked')).toBe('false');
    fireEvent.click(strictBtn);

    await waitFor(() => {
      expect(useConfigStore.getState().config.speakerDiarizationSensitivity).toBe('strict');
      expect(strictBtn.getAttribute('aria-checked')).toBe('true');
    });
  });

  it('disables sensitivity controls when speaker embedding model is Off', async () => {
    setTestConfig({
      liveSpeakerDiarizationEnabled: true,
      liveSpeakerEmbeddingModelPath: '',
    });
    renderTab(new Set());

    await waitFor(() => {
      expect(screen.getByText('Enabled')).toBeDefined();
    });

    const radioGroup = screen.getByRole('radiogroup');
    expect(radioGroup.classList.contains('is-disabled')).toBe(true);
    const disabledWrapper = radioGroup.parentElement as HTMLElement;
    fireEvent.focus(disabledWrapper);
    expect(screen.getByRole('tooltip').textContent).toBe(
      'Select a speaker embedding model to enable'
    );
    expect(screen.getByRole('tooltip').getAttribute('data-placement')).toBe('top');
    fireEvent.blur(disabledWrapper);
    const permissiveBtn = screen.getByRole('radio', {
      name: 'Permissive',
    });
    const balancedBtn = screen.getByRole('radio', {
      name: 'Balanced',
    });
    const strictBtn = screen.getByRole('radio', {
      name: 'Strict',
    });
    expect((permissiveBtn as HTMLButtonElement).disabled).toBe(true);
    expect((balancedBtn as HTMLButtonElement).disabled).toBe(true);
    expect((strictBtn as HTMLButtonElement).disabled).toBe(true);
    expect(permissiveBtn.getAttribute('title')).toBeNull();
    expect(permissiveBtn.getAttribute('aria-describedby')).toBeNull();
    expect(balancedBtn.getAttribute('title')).toBeNull();
    expect(balancedBtn.getAttribute('aria-describedby')).toBeNull();
    expect(strictBtn.getAttribute('title')).toBeNull();
    expect(strictBtn.getAttribute('aria-describedby')).toBeNull();
    expect(screen.queryByRole('tooltip')).toBeNull();
  });
  it('toggles collapse/expand via master switch without clearing model paths in configStore', async () => {
    setTestConfig({
      liveSpeakerDiarizationEnabled: false,
      liveSpeakerSegmentationModelPath: '/models/seg.onnx',
      liveSpeakerEmbeddingModelPath: '/models/embed.onnx',
    });

    renderTab(new Set());

    // When switch is off, dropdowns are not rendered
    expect(screen.queryByRole('button', { name: 'Speaker Segmentation Model' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Speaker Embedding Model' })).toBeNull();

    // Toggle switch on
    const switchEl = screen.getByRole('switch', { name: 'Speaker Diarization & Recognition' });
    expect(switchEl.getAttribute('aria-checked')).toBe('false');
    fireEvent.click(switchEl);

    await waitFor(() => {
      expect(useConfigStore.getState().config.liveSpeakerDiarizationEnabled).toBe(true);
      expect(screen.getByRole('button', { name: 'Speaker Segmentation Model' })).toBeDefined();
      expect(screen.getByRole('button', { name: 'Speaker Embedding Model' })).toBeDefined();
    });

    // Toggle switch back off
    fireEvent.click(switchEl);

    await waitFor(() => {
      expect(useConfigStore.getState().config.liveSpeakerDiarizationEnabled).toBe(false);
      expect(screen.queryByRole('button', { name: 'Speaker Segmentation Model' })).toBeNull();
      expect(screen.queryByRole('button', { name: 'Speaker Embedding Model' })).toBeNull();
      // Model paths preserved in config
      expect(useConfigStore.getState().config.liveSpeakerSegmentationModelPath).toBe(
        '/models/seg.onnx'
      );
      expect(useConfigStore.getState().config.liveSpeakerEmbeddingModelPath).toBe(
        '/models/embed.onnx'
      );
    });
  });
  it('toggles collapse/expand via master switch in batch scenario', async () => {
    setTestConfig({
      batchSpeakerDiarizationEnabled: false,
      batchSpeakerSegmentationModelPath: '/models/batch-seg.onnx',
      batchSpeakerEmbeddingModelPath: '/models/batch-embed.onnx',
    });

    renderTab(new Set());
    fireEvent.click(screen.getByRole('tab', { name: 'Batch Import' }));

    expect(screen.queryByRole('button', { name: 'Speaker Segmentation Model' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Speaker Embedding Model' })).toBeNull();

    const switchEl = screen.getByRole('switch', { name: 'Speaker Diarization & Recognition' });
    fireEvent.click(switchEl);

    await waitFor(() => {
      expect(useConfigStore.getState().config.batchSpeakerDiarizationEnabled).toBe(true);
      expect(screen.getByRole('button', { name: 'Speaker Segmentation Model' })).toBeDefined();
      expect(screen.getByRole('button', { name: 'Speaker Embedding Model' })).toBeDefined();
    });
  });

  it('allows selecting and clearing CTC alignment model in live scenario', async () => {
    setTestConfig({
      liveAlignmentModelPath: '/models/mms-300m-ctc-alignment',
    });

    renderTab(new Set(['mms-300m-ctc-alignment']));

    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'CTC Alignment Model' }).textContent).toContain(
        'MMS 300M Alignment'
      );
    });

    fireEvent.click(screen.getByRole('button', { name: 'CTC Alignment Model' }));
    fireEvent.click(screen.getByRole('option', { name: 'Off' }));

    await waitFor(() => {
      expect(useConfigStore.getState().config.liveAlignmentModelPath).toBe('');
      expect(screen.getByRole('button', { name: 'CTC Alignment Model' }).textContent).toContain(
        'Off'
      );
    });
  });

  it('allows selecting Volcengine Doubao online ASR even when no local ASR model is installed', async () => {
    setTestConfig({
      asr: {
        providers: {
          online: {
            'volcengine-doubao': {
              apiKey: 'test-api-key',
              streamingEndpoint: 'test-endpoint',
              streamingResourceId: 'test-resource-id',
              batchEndpoint: 'test-batch-endpoint',
              batchResourceId: 'test-batch-resource',
            },
          },
        },
      },
    } as any);

    renderTab(new Set());

    fireEvent.click(screen.getByRole('button', { name: 'settings.select_streaming_model' }));
    fireEvent.click(screen.getByRole('option', { name: /Volcengine/i }));

    await waitFor(() => {
      const config = useConfigStore.getState().config;
      expect(config.streamingModelPath).toBe('');
      expect(config.asr?.selections.live).toMatchObject({
        engine: 'online',
        mode: 'streaming',
        modelPath: '',
        providerId: 'volcengine-doubao',
        profileId: 'volcengine-doubao-default',
      });
      expect(config.asr?.selections.caption.engine).toBe('online');
      expect(config.asr?.selections.voiceTyping.engine).toBe('online');
    });
    screen.getByText('Audio will be sent to the cloud for recognition.');
  });

  it('keeps a selected Volcengine batch slot when local ASR models are not installed', async () => {
    setTestConfig({
      asr: {
        providers: {
          online: {
            'volcengine-doubao': {
              apiKey: 'test',
              streamingEndpoint: 'test',
              streamingResourceId: 'test',
              batchEndpoint: 'test',
              batchResourceId: 'test',
            },
          },
        },
        selections: {
          live: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
          caption: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
          voiceTyping: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
          batch: {
            engine: 'online',
            mode: 'batch',
            modelId: null,
            modelPath: '',
            providerId: 'volcengine-doubao',
            profileId: 'volcengine-doubao-default',
          },
        },
      },
      batchModelPath: '',
    } as any);

    renderTab(new Set());

    fireEvent.click(screen.getByRole('tab', { name: 'Batch Import' }));

    await waitFor(() => {
      screen.getByRole('button', { name: /Seed-ASR.*Volcengine/i });
      expect(useConfigStore.getState().config.asr?.selections.batch.engine).toBe('online');
    });
  });

  it('keeps Volcengine local batch import on flash mode and disables async URL-only modes', async () => {
    setTestConfig({
      asr: {
        selections: {
          live: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
          caption: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
          voiceTyping: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
          batch: {
            engine: 'online',
            mode: 'batch',
            modelId: null,
            modelPath: '',
            providerId: 'volcengine-doubao',
            profileId: 'volcengine-doubao-default',
          },
        },
        providers: {
          online: {
            'volcengine-doubao': {
              apiKey: 'volc-test-key',
              streamingEndpoint: 'wss://openspeech.bytedance.com/api/v3/sauc/bigmodel_async',
              streamingResourceId: 'volc.seedasr.sauc.duration',
              batchEndpoint: 'https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash',
              batchResourceId: 'volc.bigasr.auc_turbo',
            },
          },
        },
      },
    } as any);

    renderTab(new Set());

    // Expand the Volcengine cloud ASR provider card to reveal batch mode dropdown
    fireEvent.click(screen.getByRole('button', { name: /Volcengine/i }));

    fireEvent.click(screen.getByRole('button', { name: 'Flash (Sync Direct)' }));

    const standardOption = screen.getByRole('option', { name: /Standard \(Async Polling\)/i });
    const offpeakOption = screen.getByRole('option', { name: /Off-peak \(Discount Async\)/i });

    expect((standardOption as HTMLButtonElement).disabled).toBe(true);
    expect((offpeakOption as HTMLButtonElement).disabled).toBe(true);
    expect(
      screen.getAllByText(
        'Requires a public audio URL; local batch import does not support it yet.'
      ).length
    ).toBeGreaterThan(0);

    fireEvent.click(standardOption);

    await waitFor(() => {
      expect(
        useConfigStore.getState().config.asr?.providers?.online?.['volcengine-doubao']
      ).toMatchObject({
        batchEndpoint: 'https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash',
        batchResourceId: 'volc.bigasr.auc_turbo',
      });
    });
  });

  it('renders GPU acceleration dropdown options and disables platform-unsupported options', async () => {
    setTestConfig({
      gpuAcceleration: 'auto',
    });

    renderTab(new Set());

    await activateBatchScenarioAndExpandAdvanced();

    const gpuDropdownButton = screen.getByRole('button', { name: 'Auto' });
    fireEvent.click(gpuDropdownButton);

    const autoOption = screen.getByRole('option', { name: 'Auto' });
    const cpuOption = screen.getByRole('option', { name: 'Off' });
    const vulkanOption = screen.getByRole('option', { name: /^Vulkan/ });
    const metalOption = screen.getByRole('option', { name: /^Metal/ });
    const cudaOption = screen.getByRole('option', { name: /^CUDA/ });

    expect((autoOption as HTMLButtonElement).disabled).toBe(false);
    expect((cpuOption as HTMLButtonElement).disabled).toBe(false);
    expect((vulkanOption as HTMLButtonElement).disabled).toBe(false);
    expect((metalOption as HTMLButtonElement).disabled).toBe(true);
    expect((cudaOption as HTMLButtonElement).disabled).toBe(false);

    fireEvent.click(vulkanOption);

    await waitFor(() => {
      expect(useConfigStore.getState().config.gpuAcceleration).toBe('vulkan');
    });
  });

  it('prompts user to download and install CUDA addon when selecting uninstalled CUDA', async () => {
    const confirmSpy = vi.spyOn(useDialogStore.getState(), 'confirm').mockResolvedValueOnce(true);
    const alertSpy = vi.spyOn(useDialogStore.getState(), 'alert').mockResolvedValueOnce(undefined);
    vi.mocked(cudaAddonService.getStatus)
      .mockResolvedValueOnce({
        isInstalled: false,
        isActive: false,
        isCompatible: false,
        path: '/runtimes/cuda',
        missingFiles: ['cudart64_12.dll'],
        validationError: null,
        version: null,
        cudaVersion: null,
        llamaCppRef: null,
        sherpaOnnxVersion: null,
        requiredLlamaCppRef: 'b11429',
        requiredSherpaOnnxVersion: '2.0.4',
        requiredVersion: '0.3.0',
        requiredCudaVersion: '12.4',
        downloadUrl: 'https://example.com/cuda-addon.tar.gz',
        expectedSha256: 'a'.repeat(64),
        updateAvailable: true,
        updateCheckError: null,
      })
      .mockResolvedValueOnce({
        isInstalled: true,
        isActive: true,
        isCompatible: true,
        path: '/runtimes/cuda',
        missingFiles: [],
        validationError: null,
        version: '0.3.0',
        cudaVersion: '12.4',
        llamaCppRef: 'b11429',
        sherpaOnnxVersion: '2.0.4',
        requiredLlamaCppRef: 'b11429',
        requiredSherpaOnnxVersion: '2.0.4',
        requiredVersion: '0.3.0',
        requiredCudaVersion: '12.4',
        downloadUrl: 'https://example.com/cuda-addon.tar.gz',
        expectedSha256: 'a'.repeat(64),
        updateAvailable: false,
        updateCheckError: null,
      });

    setTestConfig({
      gpuAcceleration: 'auto',
    });

    renderTab(new Set());

    await activateBatchScenarioAndExpandAdvanced();

    const gpuDropdownButton = screen.getByRole('button', { name: 'Auto' });
    fireEvent.click(gpuDropdownButton);

    const cudaOption = screen.getByRole('option', { name: /^CUDA/ });
    fireEvent.click(cudaOption);

    await waitFor(() => {
      expect(confirmSpy).toHaveBeenCalledTimes(1);
      expect(useConfigStore.getState().config.gpuAcceleration).toBe('cuda');
      expect(alertSpy).toHaveBeenCalledTimes(1);
      expect(cudaAddonService.downloadAndInstall).toHaveBeenCalledWith(
        expect.objectContaining({
          customUrl: 'https://example.com/cuda-addon.tar.gz',
          expectedSha256: 'a'.repeat(64),
          version: '0.3.0',
        })
      );
    });
  });

  it('disables CUDA, hides addon install prompt, and skips download flow when no NVIDIA GPU is detected', async () => {
    const confirmSpy = vi.spyOn(useDialogStore.getState(), 'confirm');
    vi.mocked(cudaAddonService.getGpuCapabilities).mockResolvedValueOnce({
      os: 'windows',
      arch: 'x86_64',
      backends: {
        cuda: false,
        vulkan: true,
        metal: false,
        nvidiaGpuDetected: false,
        llamaCpp: { cuda: false, vulkan: true, metal: false },
        onnx: { cuda: false, vulkan: false, metal: false },
      },
    });
    vi.mocked(cudaAddonService.getStatus).mockResolvedValueOnce(
      cudaAddonInspection({
        updateCheckError: 'offline',
      })
    );
    setTestConfig({ gpuAcceleration: 'auto' });
    renderTab(new Set());
    await activateBatchScenarioAndExpandAdvanced();

    await waitFor(() => {
      expect(cudaAddonService.getGpuCapabilities).toHaveBeenCalled();
    });
    expect(screen.queryByText(/Installed:/)).toBeNull();
    expect(screen.queryByText(/Unable to check compatible addon version/)).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Auto' }));
    const cudaOption = screen.getByRole('option', { name: /^CUDA/ });
    expect((cudaOption as HTMLButtonElement).disabled).toBe(true);
    expect(cudaOption.textContent).toContain('No NVIDIA GPU detected');
    fireEvent.click(cudaOption);

    expect(confirmSpy).not.toHaveBeenCalled();
    expect(cudaAddonService.downloadAndInstall).not.toHaveBeenCalled();
    expect(useConfigStore.getState().config.gpuAcceleration).toBe('auto');
  });

  it('does not enable CUDA when addon status cannot be checked', async () => {
    vi.mocked(cudaAddonService.getStatus)
      .mockRejectedValueOnce(new Error('offline'))
      .mockRejectedValueOnce(new Error('offline'));
    const alertSpy = vi.spyOn(useDialogStore.getState(), 'alert').mockResolvedValueOnce(undefined);
    setTestConfig({ gpuAcceleration: 'auto' });
    renderTab(new Set());
    await activateBatchScenarioAndExpandAdvanced();

    fireEvent.click(screen.getByRole('button', { name: 'Auto' }));
    fireEvent.click(screen.getByRole('option', { name: /^CUDA/ }));

    await waitFor(() => {
      expect(useConfigStore.getState().config.gpuAcceleration).toBe('auto');
      expect(alertSpy).toHaveBeenCalledWith('Error: offline', expect.anything());
    });
    expect(cudaAddonService.downloadAndInstall).not.toHaveBeenCalled();
  });

  it('does not download an outdated addon when the user declines the update', async () => {
    const confirmSpy = vi.spyOn(useDialogStore.getState(), 'confirm').mockResolvedValueOnce(false);
    vi.mocked(cudaAddonService.getStatus).mockResolvedValueOnce(
      cudaAddonInspection({
        isInstalled: true,
        isCompatible: false,
        version: '0.1.0',
        cudaVersion: '12.4',
        llamaCppRef: 'old-ref',
        sherpaOnnxVersion: '2.0.1',
      })
    );
    setTestConfig({ gpuAcceleration: 'auto' });
    renderTab(new Set());
    await activateBatchScenarioAndExpandAdvanced();

    fireEvent.click(screen.getByRole('button', { name: 'Auto' }));
    const cudaOption = screen.getByRole('option', { name: /^CUDA/ });
    expect(cudaOption.textContent).toContain('Update available');
    fireEvent.click(cudaOption);

    await waitFor(() => expect(confirmSpy).toHaveBeenCalledTimes(1));
    expect(useConfigStore.getState().config.gpuAcceleration).toBe('auto');
    expect(cudaAddonService.downloadAndInstall).not.toHaveBeenCalled();
  });

  it('enables CUDA for a compatible addon when the update check fails', async () => {
    const offlineStatus = cudaAddonInspection({
      isInstalled: true,
      isActive: true,
      isCompatible: true,
      version: '0.3.0',
      cudaVersion: '12.4',
      llamaCppRef: 'b11429',
      sherpaOnnxVersion: '2.0.4',
      requiredVersion: null,
      requiredCudaVersion: null,
      downloadUrl: null,
      expectedSha256: null,
      updateAvailable: false,
      updateCheckError: 'Failed to query CUDA addon releases: offline',
    });
    vi.mocked(cudaAddonService.getStatus)
      .mockResolvedValueOnce(offlineStatus)
      .mockResolvedValueOnce(offlineStatus);
    const confirmSpy = vi.spyOn(useDialogStore.getState(), 'confirm');
    const alertSpy = vi.spyOn(useDialogStore.getState(), 'alert').mockResolvedValue(undefined);
    setTestConfig({ gpuAcceleration: 'auto' });
    renderTab(new Set());
    await activateBatchScenarioAndExpandAdvanced();

    fireEvent.click(screen.getByRole('button', { name: 'Auto' }));
    const cudaOption = screen.getByRole('option', { name: /^CUDA/ });
    expect(cudaOption.textContent).toContain('Ready');
    fireEvent.click(cudaOption);

    await waitFor(() => {
      expect(useConfigStore.getState().config.gpuAcceleration).toBe('cuda');
    });
    expect(confirmSpy).not.toHaveBeenCalled();
    expect(alertSpy).not.toHaveBeenCalled();
    expect(cudaAddonService.downloadAndInstall).not.toHaveBeenCalled();
  });

  it('activates and switches to CUDA for a compatible inactive addon even when an optional update is available', async () => {
    const inactiveCompatibleStatus = cudaAddonInspection({
      isInstalled: true,
      isActive: false,
      isCompatible: true,
      version: '0.3.0',
      cudaVersion: '12.4',
      llamaCppRef: 'b11429',
      sherpaOnnxVersion: '2.0.4',
      requiredVersion: '0.3.1',
      updateAvailable: true,
    });
    const activatedStatus = { ...inactiveCompatibleStatus, isActive: true };
    vi.mocked(cudaAddonService.getStatus).mockResolvedValueOnce(inactiveCompatibleStatus);
    vi.mocked(cudaAddonService.activate).mockResolvedValueOnce(activatedStatus);

    setTestConfig({ gpuAcceleration: 'auto' });
    renderTab(new Set());
    await activateBatchScenarioAndExpandAdvanced();

    fireEvent.click(screen.getByRole('button', { name: 'Auto' }));
    fireEvent.click(screen.getByRole('option', { name: /^CUDA/ }));

    await waitFor(() => {
      expect(cudaAddonService.activate).toHaveBeenCalledTimes(1);
      expect(useConfigStore.getState().config.gpuAcceleration).toBe('cuda');
    });
    expect(cudaAddonService.downloadAndInstall).not.toHaveBeenCalled();
  });

  it('shows an update action for an installed addon with incompatible dependencies', async () => {
    const confirmSpy = vi.spyOn(useDialogStore.getState(), 'confirm').mockResolvedValueOnce(true);
    const alertSpy = vi.spyOn(useDialogStore.getState(), 'alert').mockResolvedValueOnce(undefined);
    vi.mocked(cudaAddonService.getStatus)
      .mockResolvedValueOnce({
        isInstalled: true,
        isActive: false,
        isCompatible: false,
        path: '/runtimes/cuda',
        missingFiles: [],
        validationError: null,
        version: '0.1.0',
        cudaVersion: '12.4',
        llamaCppRef: 'old-ref',
        sherpaOnnxVersion: '2.0.1',
        requiredLlamaCppRef: 'b11429',
        requiredSherpaOnnxVersion: '2.0.4',
        requiredVersion: '0.3.0',
        requiredCudaVersion: '12.4',
        downloadUrl: 'https://example.com/cuda-addon.tar.gz',
        expectedSha256: 'a'.repeat(64),
        updateAvailable: true,
        updateCheckError: null,
      })
      .mockResolvedValueOnce({
        isInstalled: true,
        isActive: true,
        isCompatible: true,
        path: '/runtimes/cuda',
        missingFiles: [],
        validationError: null,
        version: '0.3.0',
        cudaVersion: '12.4',
        llamaCppRef: 'b11429',
        sherpaOnnxVersion: '2.0.4',
        requiredLlamaCppRef: 'b11429',
        requiredSherpaOnnxVersion: '2.0.4',
        requiredVersion: '0.3.0',
        requiredCudaVersion: '12.4',
        downloadUrl: 'https://example.com/cuda-addon.tar.gz',
        expectedSha256: 'a'.repeat(64),
        updateAvailable: false,
        updateCheckError: null,
      });
    setTestConfig({ gpuAcceleration: 'auto' });
    renderTab(new Set());

    const updateButton = await screen.findByRole('button', { name: 'Update' });
    fireEvent.click(updateButton);

    await waitFor(() => {
      expect(confirmSpy).toHaveBeenCalledTimes(1);
      expect(cudaAddonService.downloadAndInstall).toHaveBeenCalledWith(
        expect.objectContaining({ version: '0.3.0', expectedSha256: 'a'.repeat(64) })
      );
      // Updating an addon must not silently switch the user's acceleration setting.
      expect(useConfigStore.getState().config.gpuAcceleration).toBe('auto');
      expect(alertSpy).toHaveBeenCalledTimes(1);
    });
  });

  it('keeps CUDA disabled when addon download fails', async () => {
    vi.spyOn(useDialogStore.getState(), 'confirm').mockResolvedValueOnce(true);
    const alertSpy = vi.spyOn(useDialogStore.getState(), 'alert').mockResolvedValueOnce(undefined);
    vi.mocked(cudaAddonService.downloadAndInstall).mockRejectedValueOnce(
      new Error('download failed')
    );
    setTestConfig({ gpuAcceleration: 'auto' });
    renderTab(new Set());

    fireEvent.click(await screen.findByRole('button', { name: 'Download' }));

    await waitFor(() => {
      expect(useConfigStore.getState().config.gpuAcceleration).toBe('auto');
      expect(alertSpy).toHaveBeenCalledWith('Error: download failed', expect.anything());
    });
  });

  it('hides batch VAD toggle, companion models, and speaker panel when online ASR is selected for batch scenario', async () => {
    setTestConfig({
      batchVadEnabled: true,
      asr: {
        selections: {
          batch: {
            engine: 'online',
            mode: 'batch',
            modelId: null,
            modelPath: '',
            providerId: 'volcengine-doubao',
            profileId: 'volcengine-doubao-default',
          },
        },
        providers: {
          online: {
            'volcengine-doubao': {
              apiKey: 'test-key',
              streamingEndpoint: 'wss://test.example.com',
              streamingResourceId: 'res-live',
              batchEndpoint: 'https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash',
              batchResourceId: 'volc.bigasr.auc_turbo',
            },
          },
        },
      },
    });

    renderTab(new Set());

    // Switch to batch scenario
    fireEvent.click(screen.getByRole('tab', { name: 'Batch Import' }));

    // 1. Batch VAD toggle should NOT be visible
    expect(screen.queryByText('settings.batch_vad_enabled')).toBeNull();

    // 2. Local speaker dropdowns should NOT be visible
    expect(screen.queryByRole('button', { name: 'Speaker Segmentation Model' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Speaker Embedding Model' })).toBeNull();

    // 2b. Cloud speaker panel SHOULD be visible for Volcengine
    const cloudSpeakerPanel = screen.getByTestId('cloud-speaker-panel');
    expect(cloudSpeakerPanel).toBeDefined();

    // 2c. Toggle the cloud speaker switch
    const cloudSwitch = within(cloudSpeakerPanel).getByRole('switch');
    expect(cloudSwitch.getAttribute('aria-checked')).toBe('true');
    fireEvent.click(cloudSwitch);

    await waitFor(() => {
      const config = useConfigStore.getState().config;
      expect(config.asr?.providers?.online?.['volcengine-doubao']?.speakerDiarization).toBe(false);
    });
    // 3. CTC Alignment Model should NOT be visible
    expect(screen.queryByRole('button', { name: 'CTC Alignment Model' })).toBeNull();

    // 4. Expand advanced settings accordion
    const advancedHeader = await screen.findByRole('button', { name: /Advanced Settings/i });
    if (advancedHeader.getAttribute('aria-expanded') !== 'true') {
      fireEvent.click(advancedHeader);
    }

    // 5. Cloud automated processing hint should be displayed
    expect(
      screen.getByText(/Cloud ASR automatically handles voice activity detection/)
    ).toBeDefined();

    // 6. Local VAD / punctuation dropdowns should NOT be displayed
    expect(screen.queryByRole('button', { name: 'VAD Model' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Punctuation Model' })).toBeNull();
  });

  it('does not display cloud speaker panel when an unsupported online provider is selected', async () => {
    setTestConfig({
      asr: {
        selections: {
          batch: {
            engine: 'online',
            mode: 'batch',
            modelId: null,
            modelPath: '',
            providerId: 'groq-whisper',
            profileId: 'groq-whisper-default',
          },
        },
        providers: {
          online: {
            'groq-whisper': {
              apiKey: 'test-groq-key',
              batchEndpoint: 'https://api.groq.com/openai/v1/audio/transcriptions',
              model: 'whisper-large-v3-turbo',
            },
          },
        },
      },
    });

    renderTab(new Set());
    fireEvent.click(screen.getByRole('tab', { name: 'Batch Import' }));

    // Neither local nor cloud speaker panel should be shown
    expect(screen.queryByRole('button', { name: 'Speaker Segmentation Model' })).toBeNull();
    expect(screen.queryByTestId('cloud-speaker-panel')).toBeNull();
  });

  it('allows configuring local speaker embedding model when cloud speaker diarization is enabled', async () => {
    setTestConfig({
      asr: {
        selections: {
          batch: {
            engine: 'online',
            mode: 'batch',
            modelId: null,
            modelPath: '',
            providerId: 'volcengine-doubao',
            profileId: 'volcengine-doubao-default',
          },
        },
        providers: {
          online: {
            'volcengine-doubao': {
              apiKey: 'test-key',
              batchEndpoint: 'https://example.com/flash',
              batchResourceId: 'res-1',
              speakerDiarization: true,
            },
          },
        },
      },
    });

    renderTab(new Set(['3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx']));
    fireEvent.click(screen.getByRole('tab', { name: 'Batch Import' }));

    const cloudSpeakerPanel = screen.getByTestId('cloud-speaker-panel');
    expect(cloudSpeakerPanel).toBeDefined();

    // Local speaker embedding model dropdown should be present in cloud speaker panel
    const localEmbeddingDropdown = within(cloudSpeakerPanel).getByRole('button', {
      name: /Local Speaker Embedding Model/i,
    });
    expect(localEmbeddingDropdown).toBeDefined();

    // Select a speaker embedding model
    fireEvent.click(localEmbeddingDropdown);
    const option = await screen.findByRole('option', { name: /3DSpeaker|CAMPPlus/ });
    fireEvent.click(option);

    await waitFor(() => {
      const config = useConfigStore.getState().config;
      expect(config.batchSpeakerEmbeddingModelPath).toBeTruthy();
    });

    // Separation sensitivity should now be visible
    expect(within(cloudSpeakerPanel).getByRole('radiogroup')).toBeDefined();
  });

  it('formats cloud model dropdown options as "model · provider" for single and multiple models', async () => {
    setTestConfig({
      asr: {
        providers: {
          online: {
            'volcengine-doubao': {
              apiKey: 'test-key',
              streamingEndpoint: 'wss://openspeech.bytedance.com/api/v3/sauc/bigmodel_async',
              streamingResourceId: 'volc.seedasr.sauc.duration',
              batchEndpoint: 'https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash',
              batchResourceId: 'volc.bigasr.auc_turbo',
            },
            'groq-whisper': {
              apiKey: 'test-groq-key',
              batchEndpoint: 'https://api.groq.com/openai/v1/audio/transcriptions',
              addedModels: ['whisper-large-v3-turbo', 'whisper-large-v3'],
            },
          },
        },
      },
    });
    renderTab(new Set());

    // Open Live Streaming model dropdown (Volcengine has 1 streaming model: Seed-ASR)
    fireEvent.click(screen.getByRole('button', { name: 'settings.select_streaming_model' }));
    const liveOption = screen.getByRole('option', {
      name: /Seed-ASR 流式版 \(Streaming\) · Volcengine/i,
    });
    expect(liveOption).toBeDefined();
    // Select the live option to close dropdown and update selection
    fireEvent.click(liveOption);

    // Switch to Batch Import scenario
    fireEvent.click(screen.getByRole('tab', { name: 'Batch Import' }));
    fireEvent.click(screen.getByRole('button', { name: 'settings.select_batch_model' }));
    // Volcengine has 1 batch model: Seed-ASR 极速版 (Flash)
    const volcBatchOption = screen.getByRole('option', {
      name: /Seed-ASR 极速版 \(Flash\) · Volcengine/i,
    });
    expect(volcBatchOption).toBeDefined();

    // Groq has 2 batch models: both should be formatted as "model · provider"
    const options = screen.getAllByRole('option');
    const labels = options.map((opt) => opt.getAttribute('aria-label') || opt.textContent);
    expect(labels).toContain('Seed-ASR 极速版 (Flash) · Volcengine');
    expect(labels).toContain('Whisper Large v3 Turbo · Groq');
    expect(labels).toContain('Whisper Large v3 · Groq');

    // All cloud model options should render consistent 14x14 cloud icons
    const cloudIcons = options.map((opt) => opt.querySelector('.model-dropdown-cloud-icon'));
    expect(cloudIcons.every((icon) => icon !== null)).toBe(true);
    for (const icon of cloudIcons) {
      expect(icon?.getAttribute('width')).toBe('14');
      expect(icon?.getAttribute('height')).toBe('14');
    }
  });

  it('disables Vulkan and CUDA options on non-x86_64 architectures', async () => {
    vi.mocked(cudaAddonService.getGpuCapabilities).mockResolvedValueOnce({
      os: 'windows',
      arch: 'aarch64',
      backends: {
        cuda: false,
        vulkan: false,
        metal: false,
        nvidiaGpuDetected: false,
        llamaCpp: { cuda: false, vulkan: false, metal: false },
        onnx: { cuda: false, vulkan: false, metal: false },
      },
    });
    setTestConfig({ gpuAcceleration: 'auto' });
    renderTab(new Set());
    await activateBatchScenarioAndExpandAdvanced();

    await waitFor(() => {
      expect(cudaAddonService.getGpuCapabilities).toHaveBeenCalled();
    });
    fireEvent.click(screen.getByRole('button', { name: 'Auto' }));

    await waitFor(() => {
      const vulkanOption = screen.getByRole('option', { name: /Vulkan/i });
      const cudaOption = screen.getByRole('option', { name: /^CUDA/i });
      expect(
        (vulkanOption as HTMLButtonElement).disabled ||
          vulkanOption.getAttribute('aria-disabled') === 'true'
      ).toBe(true);
      expect(
        (cudaOption as HTMLButtonElement).disabled ||
          cudaOption.getAttribute('aria-disabled') === 'true'
      ).toBe(true);
      expect(cudaOption.textContent).toContain('Only supported on 64-bit x86 systems');
    });
  });

  it('disables Vulkan on x86_64 when the runtime reports no Vulkan backend support', async () => {
    vi.mocked(cudaAddonService.getGpuCapabilities).mockResolvedValueOnce({
      os: 'windows',
      arch: 'x86_64',
      backends: {
        cuda: false,
        vulkan: false,
        metal: false,
        nvidiaGpuDetected: true,
        llamaCpp: { cuda: false, vulkan: false, metal: false },
        onnx: { cuda: false, vulkan: false, metal: false },
      },
    });
    setTestConfig({ gpuAcceleration: 'auto' });
    renderTab(new Set());
    await activateBatchScenarioAndExpandAdvanced();

    await waitFor(() => {
      expect(cudaAddonService.getGpuCapabilities).toHaveBeenCalled();
    });
    fireEvent.click(screen.getByRole('button', { name: 'Auto' }));

    await waitFor(() => {
      const vulkanOption = screen.getByRole('option', { name: /Vulkan/i });
      const cudaOption = screen.getByRole('option', { name: /^CUDA/i });
      expect(
        (vulkanOption as HTMLButtonElement).disabled ||
          vulkanOption.getAttribute('aria-disabled') === 'true'
      ).toBe(true);
      expect(
        (cudaOption as HTMLButtonElement).disabled ||
          cudaOption.getAttribute('aria-disabled') === 'true'
      ).toBe(false);
    });
  });

  it('displays the specific Vulkan unavailability reason when the driver loader is too old', async () => {
    vi.mocked(cudaAddonService.getGpuCapabilities).mockResolvedValueOnce({
      os: 'windows',
      arch: 'x86_64',
      backends: {
        cuda: false,
        vulkan: false,
        metal: false,
        nvidiaGpuDetected: false,
        vulkanUnavailableReason: 'loader_too_old',
        llamaCpp: { cuda: false, vulkan: false, metal: false },
        onnx: { cuda: false, vulkan: false, metal: false },
      },
    });
    setTestConfig({ gpuAcceleration: 'auto' });
    renderTab(new Set());
    await activateBatchScenarioAndExpandAdvanced();

    await waitFor(() => {
      expect(cudaAddonService.getGpuCapabilities).toHaveBeenCalled();
    });
    fireEvent.click(screen.getByRole('button', { name: 'Auto' }));

    await waitFor(() => {
      const vulkanOption = screen.getByRole('option', { name: /Vulkan/i });
      expect(
        (vulkanOption as HTMLButtonElement).disabled ||
          vulkanOption.getAttribute('aria-disabled') === 'true'
      ).toBe(true);
      expect(vulkanOption.textContent).toContain('Vulkan 1.2+');
    });
  });

  it('still allows removing an installed CUDA addon when no NVIDIA GPU is detected', async () => {
    const installedStatus = cudaAddonInspection({
      isInstalled: true,
      isActive: false,
      isCompatible: true,
      version: '0.3.0',
      cudaVersion: '12.4',
      llamaCppRef: 'b11429',
      sherpaOnnxVersion: '2.0.4',
      updateAvailable: true,
      updateCheckError: 'offline',
    });
    vi.mocked(cudaAddonService.getGpuCapabilities).mockResolvedValueOnce({
      os: 'windows',
      arch: 'x86_64',
      backends: {
        cuda: false,
        vulkan: true,
        metal: false,
        nvidiaGpuDetected: false,
        llamaCpp: { cuda: false, vulkan: true, metal: false },
        onnx: { cuda: false, vulkan: false, metal: false },
      },
    });
    vi.mocked(cudaAddonService.getStatus).mockResolvedValueOnce(installedStatus);
    setTestConfig({ gpuAcceleration: 'auto' });
    renderTab(new Set());
    await activateBatchScenarioAndExpandAdvanced();

    expect(await screen.findByRole('button', { name: 'Remove CUDA' })).toBeDefined();
    expect(screen.getByText(/Installed: 0\.3\.0/)).toBeDefined();
    expect(screen.queryByRole('button', { name: 'Update' })).toBeNull();
    expect(screen.queryByText(/Unable to check compatible addon version/)).toBeNull();
  });

  it('uninstalls an installed CUDA addon and resets gpuAcceleration from cuda to auto', async () => {
    const installedStatus = cudaAddonInspection({
      isInstalled: true,
      isActive: true,
      isCompatible: true,
      version: '0.3.0',
      cudaVersion: '12.4',
      llamaCppRef: 'b11429',
      sherpaOnnxVersion: '2.0.4',
      updateAvailable: false,
    });
    const uninstalledStatus = cudaAddonInspection({
      isInstalled: false,
      isActive: false,
      isCompatible: false,
      version: null,
      missingFiles: ['cudart64_12.dll'],
      updateAvailable: false,
    });
    vi.mocked(cudaAddonService.getStatus)
      .mockResolvedValueOnce(installedStatus)
      .mockResolvedValueOnce(uninstalledStatus);
    const confirmSpy = vi.spyOn(useDialogStore.getState(), 'confirm').mockResolvedValueOnce(true);
    const alertSpy = vi.spyOn(useDialogStore.getState(), 'alert').mockResolvedValueOnce(undefined);
    setTestConfig({ gpuAcceleration: 'cuda' });
    renderTab(new Set());
    await activateBatchScenarioAndExpandAdvanced();

    const removeButton = await screen.findByRole('button', { name: 'Remove CUDA' });
    fireEvent.click(removeButton);

    await waitFor(() => {
      expect(confirmSpy).toHaveBeenCalledTimes(1);
      expect(cudaAddonService.uninstall).toHaveBeenCalledTimes(1);
      expect(useConfigStore.getState().config.gpuAcceleration).toBe('auto');
      expect(alertSpy).toHaveBeenCalledTimes(1);
    });
  });
});
