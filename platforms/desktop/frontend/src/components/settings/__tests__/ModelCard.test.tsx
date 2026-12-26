import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { ModelInfo } from '../../../types/modelCatalog';
import { formatModelModeTag, ModelCard, resolveUniqueModeTags } from '../ModelCard';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: { defaultValue?: string } & Record<string, unknown>) => {
      if (typeof options?.defaultValue === 'string') {
        return options.defaultValue;
      }
      return key;
    },
  }),
}));

const mockModel: ModelInfo = {
  id: 'sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17',
  name: 'SenseVoice',
  description: 'settings.descriptions.sensevoice',
  type: 'sensevoice',
  engine: 'sherpa-onnx',
  size: '228 MB',
  languages: ['zh', 'en', 'ja', 'ko', 'yue'],
  languageMode: 'selectable',
  groupId: 'sensevoice',
  versionLabel: 'Int8',
  rules: {
    requiresVad: true,
    requiresPunctuation: false,
  },
  artifacts: [],
};

describe('ModelCard with ModelBrandLogo', () => {
  it('renders the model card with brand logo badge in header', () => {
    const { container } = render(
      <ModelCard
        models={[mockModel]}
        installedModels={new Set([mockModel.id])}
        downloads={{}}
        onDelete={vi.fn()}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
      />
    );

    // Verify identity wrapper and badge exists
    const identityWrapper = container.querySelector('.model-card-identity');
    expect(identityWrapper).toBeTruthy();

    const logoBadge = container.querySelector('.model-card-logo-badge');
    expect(logoBadge).toBeTruthy();

    // Verify brand logo image rendered inside badge
    const img = logoBadge?.querySelector('img');
    expect(img).toBeTruthy();
    expect(img?.getAttribute('width')).toBe('36');
    expect(img?.getAttribute('alt')).toBe('SenseVoice');

    // Verify model title
    expect(screen.getByText(/SenseVoice · Int8/)).toBeTruthy();
  });

  it('renders family brand logo when multiple versions are present', () => {
    const fp32Model: ModelInfo = {
      ...mockModel,
      id: 'sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17',
      versionLabel: 'Fp32',
    };

    const { container } = render(
      <ModelCard
        models={[mockModel, fp32Model]}
        installedModels={new Set([mockModel.id])}
        downloads={{}}
        onDelete={vi.fn()}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
      />
    );

    const logoBadge = container.querySelector('.model-card-logo-badge');
    expect(logoBadge).toBeTruthy();
    expect(logoBadge?.querySelector('img')).toBeTruthy();

    // In multi-version family card, the header shows the base family name
    expect(screen.getByText('SenseVoice')).toBeTruthy();
  });

  it('does not render logo badge for non-ASR models (e.g. VAD or punctuation)', () => {
    const vadModel: ModelInfo = {
      ...mockModel,
      id: 'silero-vad',
      name: 'Silero - VAD',
      type: 'vad',
      groupId: 'vad',
      versionLabel: undefined,
    };

    const { container } = render(
      <ModelCard
        models={[vadModel]}
        installedModels={new Set([vadModel.id])}
        downloads={{}}
        onDelete={vi.fn()}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
      />
    );

    expect(container.querySelector('.model-card-logo-badge')).toBeNull();
    expect(screen.getByText('Silero - VAD')).toBeTruthy();
  });
});

describe('ModelCard mode tags', () => {
  it('renders "Live" tag instead of "Streaming" for models with streaming mode', () => {
    const streamingModel: ModelInfo = {
      ...mockModel,
      modes: ['streaming'],
    };

    render(
      <ModelCard
        models={[streamingModel]}
        installedModels={new Set([streamingModel.id])}
        downloads={{}}
        onDelete={vi.fn()}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
      />
    );

    expect(screen.getByText('Live')).toBeTruthy();
    expect(screen.queryByText('Streaming')).toBeNull();
  });

  it('renders "Live" and "Batch" tags without duplication', () => {
    const dualModeModel: ModelInfo = {
      ...mockModel,
      modes: ['streaming', 'batch'],
    };

    render(
      <ModelCard
        models={[dualModeModel]}
        installedModels={new Set([dualModeModel.id])}
        downloads={{}}
        onDelete={vi.fn()}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
      />
    );

    expect(screen.getByText('Live')).toBeTruthy();
    expect(screen.getByText('Batch')).toBeTruthy();
    expect(screen.queryByText('Streaming')).toBeNull();
  });

  it('formats model mode tags correctly and deduplicates equivalent modes', () => {
    expect(formatModelModeTag('streaming')).toBe('Live');
    expect(formatModelModeTag('live')).toBe('Live');
    expect(formatModelModeTag('batch')).toBe('Batch');
    expect(resolveUniqueModeTags(['streaming', 'live', 'batch'])).toEqual(['Live', 'Batch']);
  });
});

describe('ModelCard interrupted download', () => {
  it('renders interrupted chip and resume tooltip for single-version model', () => {
    const interruptedModel: ModelInfo = {
      ...mockModel,
      interruptedDownload: {
        modelId: mockModel.id,
        downloadedBytes: 114000000,
        totalBytes: 228000000,
        percentage: 50,
      },
    };

    const { container } = render(
      <ModelCard
        models={[interruptedModel]}
        installedModels={new Set()}
        downloads={{}}
        onDelete={vi.fn()}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
      />
    );

    const chip = container.querySelector('.model-status-interrupted');
    expect(chip).toBeTruthy();
    expect(chip?.textContent).toContain('50%');

    const downloadBtn = screen.getByRole('button', { name: /SenseVoice/i });
    fireEvent.focus(downloadBtn);
    expect(screen.getByRole('tooltip').textContent).toContain('50%');
  });

  it('renders interrupted chip in version row for multi-version model', () => {
    const int8Interrupted: ModelInfo = {
      ...mockModel,
      interruptedDownload: {
        modelId: mockModel.id,
        downloadedBytes: 114000000,
        totalBytes: 228000000,
        percentage: 50,
      },
    };
    const fp32Model: ModelInfo = {
      ...mockModel,
      id: 'sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17',
      versionLabel: 'Fp32',
      interruptedDownload: undefined,
    };

    const { container } = render(
      <ModelCard
        models={[int8Interrupted, fp32Model]}
        installedModels={new Set()}
        downloads={{}}
        onDelete={vi.fn()}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
      />
    );

    const chips = container.querySelectorAll('.model-version-row .model-status-interrupted');
    expect(chips.length).toBeGreaterThanOrEqual(1);
    expect(chips[0].textContent).toContain('50%');
  });

  it('renders interrupted chip without percentage when percentage is null', () => {
    const interruptedModel: ModelInfo = {
      ...mockModel,
      interruptedDownload: {
        modelId: mockModel.id,
        downloadedBytes: 114000000,
        totalBytes: null,
        percentage: null,
      },
    };

    const { container } = render(
      <ModelCard
        models={[interruptedModel]}
        installedModels={new Set()}
        downloads={{}}
        onDelete={vi.fn()}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
      />
    );

    const chip = container.querySelector('.model-status-interrupted');
    expect(chip).toBeTruthy();
    expect(chip?.textContent).not.toContain('0%');
    expect(chip?.textContent).toContain('Paused');
  });

  it('renders discard button and fires onDiscardDownload on click', () => {
    const interruptedModel: ModelInfo = {
      ...mockModel,
      interruptedDownload: {
        modelId: mockModel.id,
        downloadedBytes: 114000000,
        totalBytes: 228000000,
        percentage: 50,
      },
    };
    const onDiscardDownload = vi.fn();

    render(
      <ModelCard
        models={[interruptedModel]}
        installedModels={new Set()}
        downloads={{}}
        onDelete={vi.fn()}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDiscardDownload={onDiscardDownload}
      />
    );

    const discardBtn = screen.getByRole('button', {
      name: /Discard incomplete download SenseVoice/i,
    });
    expect(discardBtn).toBeTruthy();
    fireEvent.click(discardBtn);
    expect(onDiscardDownload).toHaveBeenCalledWith(interruptedModel);
  });

  it('renders cancel button with danger ghost icon style and fires onCancelDownload on click', () => {
    const onCancelDownload = vi.fn();
    render(
      <ModelCard
        models={[mockModel]}
        installedModels={new Set()}
        downloads={{ [mockModel.id]: { progress: 45, status: 'downloading' } }}
        onDelete={vi.fn()}
        onDownload={vi.fn()}
        onCancelDownload={onCancelDownload}
      />
    );

    const cancelBtn = screen.getByRole('button', { name: /cancel/i });
    expect(cancelBtn).toBeTruthy();
    expect(cancelBtn.classList.contains('btn-icon')).toBe(true);
    expect(cancelBtn.classList.contains('btn-ghost')).toBe(true);
    expect(cancelBtn.classList.contains('btn-danger')).toBe(true);
    fireEvent.click(cancelBtn);
    expect(onCancelDownload).toHaveBeenCalledWith(mockModel.id);
  });

  it('aggregates unique language badges across all variants in a multi-version family card', () => {
    const moonshineZh: ModelInfo = {
      ...mockModel,
      id: 'sherpa-onnx-moonshine-base-zh-quantized-2026-02-27',
      name: 'Moonshine',
      type: 'moonshine',
      groupId: 'moonshine-v2',
      versionLabel: 'Base ZH Quantized',
      languages: ['en', 'zh'],
    };
    const moonshineJa: ModelInfo = {
      ...moonshineZh,
      id: 'sherpa-onnx-moonshine-base-ja-quantized-2026-02-27',
      versionLabel: 'Base JA Quantized',
      languages: ['ja'],
    };
    const moonshineKo: ModelInfo = {
      ...moonshineZh,
      id: 'sherpa-onnx-moonshine-tiny-ko-quantized-2026-02-27',
      versionLabel: 'Tiny KO Quantized',
      languages: ['ko'],
    };

    render(
      <ModelCard
        models={[moonshineZh, moonshineJa, moonshineKo]}
        installedModels={new Set()}
        downloads={{}}
        onDelete={vi.fn()}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
      />
    );

    expect(screen.getByText('EN')).toBeTruthy();
    expect(screen.getByText('ZH')).toBeTruthy();
    expect(screen.getByText('JA')).toBeTruthy();
    expect(screen.getByText('KO')).toBeTruthy();
  });

  it('aggregates modes, labels, and recommendation in multi-version header and includes versionLabel in aria-label', () => {
    const v1: ModelInfo = {
      ...mockModel,
      id: 'family-v1',
      name: 'Family',
      groupId: 'family',
      versionLabel: 'V1 Int8',
      modes: ['streaming'],
      labels: ['lite'],
      isRecommended: false,
    };
    const v2: ModelInfo = {
      ...mockModel,
      id: 'family-v2',
      name: 'Family',
      groupId: 'family',
      versionLabel: 'V2 Fp32',
      modes: ['batch'],
      labels: ['accurate'],
      isRecommended: true,
    };

    render(
      <ModelCard
        models={[v1, v2]}
        installedModels={new Set()}
        downloads={{}}
        onDelete={vi.fn()}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
      />
    );

    expect(screen.getByText('Live')).toBeTruthy();
    expect(screen.getByText('Batch')).toBeTruthy();
    expect(screen.getByText('lite')).toBeTruthy();
    expect(screen.getByText('accurate')).toBeTruthy();
    expect(screen.getByText('common.recommended')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'common.download Family V1 Int8' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'common.download Family V2 Fp32' })).toBeTruthy();
  });

  it('renders ONNX Runtime label for ort engine models', () => {
    const ortModel: ModelInfo = {
      ...mockModel,
      id: 'firered-vad',
      name: 'FireRedVAD',
      type: 'vad',
      engine: 'ort',
      versionLabel: undefined,
    };

    render(
      <ModelCard
        models={[ortModel]}
        installedModels={new Set()}
        downloads={{}}
        onDelete={vi.fn()}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
      />
    );

    expect(screen.getByText('ONNX Runtime')).toBeTruthy();
  });

  it('uses family description for multi-version whisper card and shows per-variant ratings when ratings differ', () => {
    const turbo: ModelInfo = {
      ...mockModel,
      id: 'sherpa-onnx-whisper-turbo',
      name: 'Whisper',
      type: 'whisper',
      groupId: 'whisper',
      description: 'settings.descriptions.whisper_turbo',
      versionLabel: 'Large Turbo',
      ratings: { accuracy: 4, speed: 4 },
    };
    const large: ModelInfo = {
      ...turbo,
      id: 'sherpa-onnx-whisper-large-v3',
      description: 'settings.descriptions.whisper_large',
      versionLabel: 'Large-v3',
      ratings: { accuracy: 5, speed: 2 },
    };

    const { container } = render(
      <ModelCard
        models={[turbo, large]}
        installedModels={new Set()}
        downloads={{}}
        onDelete={vi.fn()}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
      />
    );

    expect(screen.getByText('settings.descriptions.whisper_family')).toBeTruthy();
    expect(container.querySelector('.model-card-tags-row .model-ratings')).toBeNull();
    expect(container.querySelectorAll('.model-version-row .model-ratings')).toHaveLength(2);
  });
});
