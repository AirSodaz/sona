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
});
