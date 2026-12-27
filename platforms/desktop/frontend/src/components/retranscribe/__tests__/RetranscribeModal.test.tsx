import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { modelService } from '../../../services/modelService';
import { useEffectiveConfigStore } from '../../../stores/effectiveConfigStore';
import type { ModelCatalogSnapshot } from '../../../types/modelCatalog';
import { RetranscribeModal } from '../RetranscribeModal';

vi.mock('react-i18next', async (importOriginal) => {
  const actual = await importOriginal<typeof import('react-i18next')>();
  return {
    ...actual,
    useTranslation: () => ({
      t: (key: string, opts?: Record<string, unknown>) =>
        typeof opts?.defaultValue === 'string' ? opts.defaultValue : key,
      i18n: { language: 'en' },
    }),
  };
});

const mockCatalog: ModelCatalogSnapshot = {
  models: [
    {
      id: 'sensevoice-small',
      name: 'SenseVoice Small',
      engine: 'sherpa-onnx',
      type: 'sensevoice',
      languages: ['zh', 'en', 'ja'],
      languageMode: 'selectable',
      isInstalled: true,
      installPath: 'C:/models/sensevoice',
    } as never,
  ],
  selectionOptions: {
    streaming: [],
    batch: [
      {
        id: 'sensevoice-small',
        label: 'SenseVoice Small',
        isInstalled: true,
      } as never,
    ],
  },
  modelPathById: { 'sensevoice-small': 'C:/models/sensevoice' },
  modelIdByNormalizedPath: { 'c:/models/sensevoice': 'sensevoice-small' },
  pathMatchTokens: [],
  dependencyRequestsByModelId: {},
} as unknown as ModelCatalogSnapshot;

describe('RetranscribeModal', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.spyOn(modelService, 'getModelCatalogSnapshot').mockResolvedValue(mockCatalog);
    useEffectiveConfigStore.setState({
      config: {
        ...useEffectiveConfigStore.getState().config,
        batchModelPath: 'C:/models/sensevoice',
        batchLanguage: 'zh',
        enableITN: true,
        batchSpeakerDiarizationEnabled: false,
        asr: {
          selections: {
            live: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
            caption: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
            voiceTyping: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
            batch: {
              engine: 'local',
              mode: 'batch',
              modelId: 'sensevoice-small',
              modelPath: 'C:/models/sensevoice',
            },
          },
          providers: { online: {} },
        },
      } as never,
    });
  });

  it('shows skipped count summary, collapsible advanced options, and confirms with selected options', async () => {
    const onConfirm = vi.fn();
    const onClose = vi.fn();

    render(
      <RetranscribeModal
        isOpen
        onClose={onClose}
        targetCount={2}
        skippedCount={1}
        onConfirm={onConfirm}
      />
    );

    await waitFor(() => {
      expect(
        screen.getByText('Re-transcribe 2 recordings (1 skipped without audio or ineligible).')
      ).toBeDefined();
    });

    // Advanced options start collapsed
    const advancedBtn = screen.getByRole('button', { name: 'Advanced options' });
    expect(advancedBtn.getAttribute('aria-expanded')).toBe('false');
    fireEvent.click(advancedBtn);
    expect(advancedBtn.getAttribute('aria-expanded')).toBe('true');

    expect(screen.getByText('Inverse text normalization (ITN)')).toBeDefined();
    expect(screen.getByText('Speaker diarization')).toBeDefined();

    fireEvent.click(screen.getByRole('button', { name: 'Start Re-transcribe' }));
    expect(onConfirm).toHaveBeenCalledWith(
      expect.objectContaining({
        modelSelectionKey: 'sensevoice-small',
        language: 'zh',
        enableItn: true,
        enableSpeakerDiarization: false,
      }),
      expect.anything()
    );
  });

  it('does not download missing dependencies on open, but dispatches download when selecting a model from dropdown', async () => {
    const downloadSpy = vi.fn();
    document.addEventListener('download-background-model', downloadSpy);
    try {
      const catalogWithMissingDeps: ModelCatalogSnapshot = {
        ...mockCatalog,
        models: [
          ...mockCatalog.models,
          {
            id: 'paraformer-batch',
            name: 'Paraformer Batch',
            engine: 'sherpa-onnx',
            type: 'paraformer',
            languages: ['zh', 'en'],
            languageMode: 'selectable',
            isInstalled: true,
            installPath: 'C:/models/paraformer',
          } as never,
        ],
        selectionOptions: {
          streaming: [],
          batch: [
            { id: 'sensevoice-small', label: 'SenseVoice Small', isInstalled: true } as never,
            { id: 'paraformer-batch', label: 'Paraformer Batch', isInstalled: true } as never,
          ],
        },
        modelPathById: {
          'sensevoice-small': 'C:/models/sensevoice',
          'paraformer-batch': 'C:/models/paraformer',
        },
        dependencyRequestsByModelId: {
          'sensevoice-small': [
            { modelId: 'fsmn-vad', configKey: 'vad', isInstalled: false, installPath: '' },
          ],
          'paraformer-batch': [
            { modelId: 'ct-punc', configKey: 'punctuation', isInstalled: false, installPath: '' },
          ],
        },
      } as unknown as ModelCatalogSnapshot;

      vi.spyOn(modelService, 'getModelCatalogSnapshot').mockResolvedValue(catalogWithMissingDeps);

      render(<RetranscribeModal isOpen onClose={vi.fn()} targetCount={1} onConfirm={vi.fn()} />);

      await waitFor(() => {
        expect(screen.getByText('SenseVoice Small')).toBeDefined();
      });
      // Opening and validating the default model must NOT trigger dependency download.
      expect(downloadSpy).not.toHaveBeenCalled();

      // Open dropdown and actively select a model that lacks its dependency.
      fireEvent.click(screen.getByRole('button', { name: /SenseVoice Small/i }));
      fireEvent.click(screen.getByRole('option', { name: /Paraformer Batch/i }));

      expect(downloadSpy).toHaveBeenCalledTimes(1);
      expect((downloadSpy.mock.calls[0][0] as CustomEvent).detail).toEqual({
        modelId: 'ct-punc',
      });
    } finally {
      document.removeEventListener('download-background-model', downloadSpy);
    }
  });

  it('preserves explicit provider::model key when a cloud provider has only one non-default added model', async () => {
    const onConfirm = vi.fn();
    useEffectiveConfigStore.setState({
      config: {
        ...useEffectiveConfigStore.getState().config,
        batchModelPath: '',
        batchLanguage: 'auto',
        enableITN: true,
        asr: {
          selections: {
            live: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
            caption: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
            voiceTyping: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
            batch: {
              engine: 'online',
              mode: 'batch',
              providerId: 'deepgram',
              modelId: 'nova-3',
              modelPath: '',
            },
          },
          providers: {
            online: {
              deepgram: {
                apiKey: 'dg-test',
                addedModels: ['nova-3'],
              },
            },
          },
        },
      } as never,
    });

    render(<RetranscribeModal isOpen onClose={vi.fn()} targetCount={1} onConfirm={onConfirm} />);

    await waitFor(() => {
      expect(screen.getByText('Default')).toBeDefined();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Start Re-transcribe' }));
    expect(onConfirm).toHaveBeenCalledWith(
      expect.objectContaining({
        modelSelectionKey: 'deepgram::nova-3',
      }),
      expect.anything()
    );
  });

  it('restores user speaker diarization choice after switching through a llama-cpp model and back', async () => {
    const onConfirm = vi.fn();
    const catalogWithLlama: ModelCatalogSnapshot = {
      ...mockCatalog,
      models: [
        ...mockCatalog.models,
        {
          id: 'qwen-llama',
          name: 'Qwen Llama',
          engine: 'llama-cpp',
          type: 'qwen3-asr',
          languages: ['auto'],
          languageMode: 'auto',
          isInstalled: true,
          installPath: 'C:/models/qwen.gguf',
        } as never,
      ],
      selectionOptions: {
        streaming: [],
        batch: [
          { id: 'sensevoice-small', label: 'SenseVoice Small', isInstalled: true } as never,
          { id: 'qwen-llama', label: 'Qwen Llama', isInstalled: true } as never,
        ],
      },
      modelPathById: {
        'sensevoice-small': 'C:/models/sensevoice',
        'qwen-llama': 'C:/models/qwen.gguf',
      },
    } as unknown as ModelCatalogSnapshot;
    vi.spyOn(modelService, 'getModelCatalogSnapshot').mockResolvedValue(catalogWithLlama);

    render(<RetranscribeModal isOpen onClose={vi.fn()} targetCount={1} onConfirm={onConfirm} />);

    await waitFor(() => {
      expect(screen.getByText('SenseVoice Small')).toBeDefined();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Advanced options' }));
    const switches = screen.getAllByRole('switch');
    // Second switch is speaker diarization (default false).
    fireEvent.click(switches[1]);
    expect(switches[1].getAttribute('aria-checked')).toBe('true');

    // Switch to llama-cpp (disables diarization) and back to SenseVoice.
    fireEvent.click(screen.getByRole('button', { name: /SenseVoice Small/i }));
    fireEvent.click(screen.getByRole('option', { name: /Qwen Llama/i }));
    fireEvent.click(screen.getByRole('button', { name: /Qwen Llama/i }));
    fireEvent.click(screen.getByRole('option', { name: /SenseVoice Small/i }));

    fireEvent.click(screen.getByRole('button', { name: 'Start Re-transcribe' }));
    expect(onConfirm).toHaveBeenCalledWith(
      expect.objectContaining({
        modelSelectionKey: 'sensevoice-small',
        enableSpeakerDiarization: true,
      }),
      expect.anything()
    );
  });

  it('expands folded provider::model key for a non-default cloud provider with one non-default added model', async () => {
    const onConfirm = vi.fn();
    useEffectiveConfigStore.setState({
      config: {
        ...useEffectiveConfigStore.getState().config,
        asr: {
          selections: {
            live: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
            caption: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
            voiceTyping: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
            batch: {
              engine: 'local',
              mode: 'batch',
              modelId: 'sensevoice-small',
              modelPath: 'C:/models/sensevoice',
            },
          },
          providers: {
            online: {
              deepgram: {
                apiKey: 'dg-test',
                model: 'nova-2',
                addedModels: ['nova-3'],
              },
            },
          },
        },
      } as never,
    });

    render(<RetranscribeModal isOpen onClose={vi.fn()} targetCount={1} onConfirm={onConfirm} />);

    await waitFor(() => {
      expect(screen.getByText('SenseVoice Small')).toBeDefined();
    });

    fireEvent.click(screen.getByRole('button', { name: /SenseVoice Small/i }));
    fireEvent.click(screen.getByRole('option', { name: /Nova-3/i }));
    fireEvent.click(screen.getByRole('button', { name: 'Start Re-transcribe' }));

    expect(onConfirm).toHaveBeenCalledWith(
      expect.objectContaining({
        modelSelectionKey: 'deepgram::nova-3',
      }),
      expect.anything()
    );
  });

  it('omits Local/Online text labels and renders cloud icon on the right with Default badge on the default model', async () => {
    useEffectiveConfigStore.setState({
      config: {
        ...useEffectiveConfigStore.getState().config,
        asr: {
          selections: {
            live: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
            caption: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
            voiceTyping: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
            batch: {
              engine: 'online',
              mode: 'batch',
              providerId: 'deepgram',
              modelId: 'nova-3',
              modelPath: '',
            },
          },
          providers: {
            online: {
              deepgram: {
                apiKey: 'dg-test',
                addedModels: ['nova-3'],
              },
            },
          },
        },
      } as never,
    });

    render(<RetranscribeModal isOpen onClose={vi.fn()} targetCount={1} onConfirm={vi.fn()} />);

    await waitFor(() => {
      expect(screen.getByText('Default')).toBeDefined();
    });

    fireEvent.click(screen.getByRole('button', { name: /Nova-3/i }));
    const localOption = screen.getByRole('option', { name: /SenseVoice Small/i });
    const cloudOption = screen.getByRole('option', { name: /Nova-3/i });

    expect(screen.queryByText('Local')).toBeNull();
    expect(screen.queryByText('Online')).toBeNull();
    expect(localOption.querySelector('.model-dropdown-cloud-icon')).toBeNull();
    expect(localOption.querySelector('.model-dropdown-option-badge')).toBeNull();

    const cloudIcon = cloudOption.querySelector('.model-dropdown-cloud-icon');
    const defaultBadge = cloudOption.querySelector('.model-dropdown-option-badge');
    const optionRow = cloudOption.querySelector('.model-dropdown-option');
    expect(cloudIcon).not.toBeNull();
    expect(cloudIcon?.getAttribute('width')).toBe('14');
    expect(cloudIcon?.getAttribute('height')).toBe('14');
    expect(defaultBadge?.textContent).toBe('Default');
    expect(optionRow?.lastElementChild).toBe(cloudIcon);
  });

  it('restores ITN default and user choice after switching through a llama-cpp model and back', async () => {
    const onConfirm = vi.fn();
    const catalogWithLlama: ModelCatalogSnapshot = {
      ...mockCatalog,
      models: [
        ...mockCatalog.models,
        {
          id: 'qwen-llama',
          name: 'Qwen Llama',
          engine: 'llama-cpp',
          type: 'qwen3-asr',
          languages: ['auto'],
          languageMode: 'auto',
          isInstalled: true,
          installPath: 'C:/models/qwen.gguf',
        } as never,
      ],
      selectionOptions: {
        streaming: [],
        batch: [
          { id: 'sensevoice-small', label: 'SenseVoice Small', isInstalled: true } as never,
          { id: 'qwen-llama', label: 'Qwen Llama', isInstalled: true } as never,
        ],
      },
      modelPathById: {
        'sensevoice-small': 'C:/models/sensevoice',
        'qwen-llama': 'C:/models/qwen.gguf',
      },
    } as unknown as ModelCatalogSnapshot;
    vi.spyOn(modelService, 'getModelCatalogSnapshot').mockResolvedValue(catalogWithLlama);

    render(<RetranscribeModal isOpen onClose={vi.fn()} targetCount={1} onConfirm={onConfirm} />);

    await waitFor(() => {
      expect(screen.getByText('SenseVoice Small')).toBeDefined();
    });

    // Switch to llama-cpp and back without touching ITN -> should restore config default (true).
    fireEvent.click(screen.getByRole('button', { name: /SenseVoice Small/i }));
    fireEvent.click(screen.getByRole('option', { name: /Qwen Llama/i }));
    fireEvent.click(screen.getByRole('button', { name: /Qwen Llama/i }));
    fireEvent.click(screen.getByRole('option', { name: /SenseVoice Small/i }));

    fireEvent.click(screen.getByRole('button', { name: 'Advanced options' }));
    const switches = screen.getAllByRole('switch');
    expect(switches[0].getAttribute('aria-checked')).toBe('true');

    // Manually turn ITN off, switch through llama-cpp and back -> should preserve manual false.
    fireEvent.click(switches[0]);
    expect(switches[0].getAttribute('aria-checked')).toBe('false');
    fireEvent.click(screen.getByRole('button', { name: /SenseVoice Small/i }));
    fireEvent.click(screen.getByRole('option', { name: /Qwen Llama/i }));
    fireEvent.click(screen.getByRole('button', { name: /Qwen Llama/i }));
    fireEvent.click(screen.getByRole('option', { name: /SenseVoice Small/i }));

    fireEvent.click(screen.getByRole('button', { name: 'Start Re-transcribe' }));
    expect(onConfirm).toHaveBeenCalledWith(
      expect.objectContaining({
        modelSelectionKey: 'sensevoice-small',
        enableItn: false,
      }),
      expect.anything()
    );
  });

  it('resets model, language, ITN, and speaker diarization when clicking Reset to defaults', async () => {
    const onConfirm = vi.fn();
    const multiCatalog: ModelCatalogSnapshot = {
      ...mockCatalog,
      models: [
        ...mockCatalog.models,
        {
          id: 'paraformer-batch',
          name: 'Paraformer Batch',
          engine: 'sherpa-onnx',
          type: 'paraformer',
          languages: ['zh', 'en'],
          languageMode: 'selectable',
          isInstalled: true,
          installPath: 'C:/models/paraformer',
        } as never,
      ],
      selectionOptions: {
        streaming: [],
        batch: [
          { id: 'sensevoice-small', label: 'SenseVoice Small', isInstalled: true } as never,
          { id: 'paraformer-batch', label: 'Paraformer Batch', isInstalled: true } as never,
        ],
      },
      modelPathById: {
        'sensevoice-small': 'C:/models/sensevoice',
        'paraformer-batch': 'C:/models/paraformer',
      },
    } as unknown as ModelCatalogSnapshot;
    vi.spyOn(modelService, 'getModelCatalogSnapshot').mockResolvedValue(multiCatalog);

    render(<RetranscribeModal isOpen onClose={vi.fn()} targetCount={1} onConfirm={onConfirm} />);

    await waitFor(() => {
      expect(screen.getByText('SenseVoice Small')).toBeDefined();
    });

    const resetBtn = screen.getByRole('button', { name: 'Reset to defaults' });
    expect((resetBtn as HTMLButtonElement).disabled).toBe(true);

    // Modify model, ITN, and speaker diarization.
    fireEvent.click(screen.getByRole('button', { name: /SenseVoice Small/i }));
    fireEvent.click(screen.getByRole('option', { name: /Paraformer Batch/i }));
    fireEvent.click(screen.getByRole('button', { name: 'Advanced options' }));
    const switches = screen.getAllByRole('switch');
    fireEvent.click(switches[0]);
    fireEvent.click(switches[1]);
    expect((resetBtn as HTMLButtonElement).disabled).toBe(false);

    // Reset back to defaults.
    fireEvent.click(resetBtn);
    expect((resetBtn as HTMLButtonElement).disabled).toBe(true);
    expect(switches[0].getAttribute('aria-checked')).toBe('true');
    expect(switches[1].getAttribute('aria-checked')).toBe('false');

    fireEvent.click(screen.getByRole('button', { name: 'Start Re-transcribe' }));
    expect(onConfirm).toHaveBeenCalledWith(
      expect.objectContaining({
        modelSelectionKey: 'sensevoice-small',
        language: 'zh',
        enableItn: true,
        enableSpeakerDiarization: false,
      }),
      expect.anything()
    );
  });

  it('shows hints when speaker diarization is enabled without required local speaker models', async () => {
    useEffectiveConfigStore.setState({
      config: {
        ...useEffectiveConfigStore.getState().config,
        batchSpeakerDiarizationEnabled: true,
        batchSpeakerSegmentationModelPath: '',
        batchSpeakerEmbeddingModelPath: '',
        asr: {
          selections: {
            live: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
            caption: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
            voiceTyping: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
            batch: {
              engine: 'local',
              mode: 'batch',
              modelId: 'sensevoice-small',
              modelPath: 'C:/models/sensevoice',
            },
          },
          providers: {
            online: {
              'volcengine-doubao': {
                apiKey: 'vc-test',
                batchEndpoint:
                  'https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash',
                batchResourceId: 'volc.bigasr.auc_turbo',
                speakerDiarization: true,
              },
            },
          },
        },
      } as never,
    });

    render(<RetranscribeModal isOpen onClose={vi.fn()} targetCount={1} onConfirm={vi.fn()} />);

    await waitFor(() => {
      expect(screen.getByText('SenseVoice Small')).toBeDefined();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Advanced options' }));
    expect(
      screen.getByText(
        'Batch speaker segmentation or embedding model is not configured. Speakers will not be separated for this run.'
      )
    ).toBeDefined();

    // Switch through the dropdown to a cloud provider that supports diarization without a local voiceprint model.
    fireEvent.click(screen.getByRole('button', { name: /SenseVoice Small/i }));
    fireEvent.click(screen.getByRole('option', { name: /Volcengine|Seed-ASR|Doubao/i }));
    await waitFor(() => {
      expect(
        screen.getByText(
          'No local voiceprint model is configured. Speakers will be separated without matching enrolled voiceprints.'
        )
      ).toBeDefined();
    });
  });

  it('shows loading state before catalog resolves and shows unconfigured reason when cloud key is missing', async () => {
    const cacheSpy = vi.spyOn(modelService, 'latestCatalogSnapshot', 'get').mockReturnValue(null);
    let resolveCatalog!: (snapshot: ModelCatalogSnapshot) => void;
    vi.spyOn(modelService, 'getModelCatalogSnapshot').mockImplementation(
      () =>
        new Promise((resolve) => {
          resolveCatalog = resolve;
        })
    );

    useEffectiveConfigStore.setState({
      config: {
        ...useEffectiveConfigStore.getState().config,
        asr: {
          selections: {
            live: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
            caption: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
            voiceTyping: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
            batch: {
              engine: 'online',
              mode: 'batch',
              providerId: 'deepgram',
              modelId: 'nova-3',
              modelPath: '',
            },
          },
          providers: {
            online: {
              deepgram: {
                apiKey: '',
                addedModels: ['nova-3'],
              },
            },
          },
        },
      } as never,
    });

    try {
      render(<RetranscribeModal isOpen onClose={vi.fn()} targetCount={1} onConfirm={vi.fn()} />);
      expect(screen.getByText('Loading available models...')).toBeDefined();
      expect(screen.queryByText('No batch models are installed or configured yet.')).toBeNull();

      resolveCatalog(mockCatalog);
      await waitFor(() => {
        expect(
          screen.getByText(
            'This cloud provider is not configured yet (e.g., missing API key). Complete setup in Model Settings.'
          )
        ).toBeDefined();
      });
      expect(
        (screen.getByRole('button', { name: 'Start Re-transcribe' }) as HTMLButtonElement).disabled
      ).toBe(true);
    } finally {
      cacheSpy.mockRestore();
    }
  });

  it('dispatches open settings event targeting the batch scenario when clicking Model Settings', async () => {
    const onClose = vi.fn();
    const settingsSpy = vi.fn();
    window.addEventListener('sona:open-settings-tab', settingsSpy);
    try {
      render(<RetranscribeModal isOpen onClose={onClose} targetCount={1} onConfirm={vi.fn()} />);
      fireEvent.click(screen.getByRole('button', { name: 'Model Settings' }));
      expect(onClose).toHaveBeenCalledTimes(1);
      expect(settingsSpy).toHaveBeenCalledTimes(1);
      expect((settingsSpy.mock.calls[0][0] as CustomEvent).detail).toEqual({
        tab: 'models',
        subTab: 'batch',
      });
    } finally {
      window.removeEventListener('sona:open-settings-tab', settingsSpy);
    }
  });
});
