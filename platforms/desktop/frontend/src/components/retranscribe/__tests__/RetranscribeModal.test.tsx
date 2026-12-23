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
});
