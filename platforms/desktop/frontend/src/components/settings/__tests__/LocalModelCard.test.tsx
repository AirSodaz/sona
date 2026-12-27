import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { LocalLlmModelCard as LocalLlmModelCardType } from '../../../bindings';
import { LocalModelCard } from '../llm/LocalModelCard';

const mockCard: LocalLlmModelCardType = {
  id: 'qwen3.5-4b',
  name: 'Qwen3.5 4B',
  model: 'Qwen/Qwen3.5-4B',
  filename: 'Qwen3.5-4B-Q4_K_M.gguf',
  description: 'settings.descriptions.qwen3_5_4b',
  backend: 'llama.cpp',
  contextWindow: 262144,
  maxOutputTokens: 4096,
  size: '~2.7 GB',
  parameters: '4B',
  quantization: 'Q4_K_M',
  modalities: ['text', 'image', 'video'],
  languages: ['zh', 'en', 'ja', 'ko'],
  capabilities: ['chat', 'reasoning', 'polish', 'summary', 'translate'],
  isRecommended: true,
  isInstalled: false,
  installedPath: null,
  installedSizeBytes: null,
  downloadUrl: 'https://example.com/model.gguf',
  downloadSizeBytes: 2740937888,
};

describe('LocalModelCard', () => {
  const defaultT = (key: string, options?: Record<string, unknown>) =>
    (options?.defaultValue as string) || key;

  it('renders model card with specs, tags, and download button when not installed', () => {
    const onDownload = vi.fn();
    const onCancelDownload = vi.fn();
    const onDelete = vi.fn();
    const onApplyFeature = vi.fn();

    render(
      <LocalModelCard
        card={mockCard}
        activeFeatures={{ polish: false, translation: false, summary: false }}
        onDownload={onDownload}
        onCancelDownload={onCancelDownload}
        onDelete={onDelete}
        onApplyFeature={onApplyFeature}
        t={defaultT}
      />
    );

    expect(screen.getByText('Qwen3.5 4B')).toBeTruthy();
    expect(screen.getByText('4B')).toBeTruthy();
    expect(screen.getAllByText('Q4_K_M').length).toBeGreaterThanOrEqual(1);
    expect(screen.getByText('256K (262,144 tokens)')).toBeTruthy();
    expect(screen.getByText('~2.7 GB')).toBeTruthy();
    expect(screen.getByText('文本')).toBeTruthy();
    expect(screen.getByText('图像')).toBeTruthy();
    expect(screen.getByText('视频')).toBeTruthy();
    expect(screen.queryByText('文本润色')).toBeNull();
    expect(screen.queryByText('长文总结')).toBeNull();
    expect(screen.queryByText('多语翻译')).toBeNull();

    expect(screen.getByText('Qwen3.5-4B-Q4_K_M.gguf')).toBeTruthy();
    const downloadBtn = screen.getByRole('button', { name: /Download|下载/i });
    expect(downloadBtn).toBeTruthy();
    fireEvent.focus(downloadBtn);
    expect(screen.getByRole('tooltip').textContent).toMatch(/Download|下载/);
    expect(screen.getByRole('tooltip').getAttribute('data-placement')).toBe('top');
    fireEvent.blur(downloadBtn);
    fireEvent.click(downloadBtn);
    expect(onDownload).toHaveBeenCalledWith(mockCard);
  });

  it('renders progress bar and cancel button when downloading', () => {
    const onCancelDownload = vi.fn();

    render(
      <LocalModelCard
        card={mockCard}
        downloadState={{
          progress: 45,
          statusText: '45% (1.2 GB / 2.7 GB)',
          downloadedBytes: 1288490188,
          totalBytes: 2740937888,
        }}
        activeFeatures={{ polish: false, translation: false, summary: false }}
        onDownload={vi.fn()}
        onCancelDownload={onCancelDownload}
        onDelete={vi.fn()}
        onApplyFeature={vi.fn()}
        t={defaultT}
      />
    );

    expect(screen.getAllByText(/45%/).length).toBeGreaterThanOrEqual(1);
    expect(screen.getByText('Qwen3.5-4B-Q4_K_M.gguf')).toBeTruthy();
    const cancelBtn = screen.getByRole('button', { name: /Cancel|取消/i });
    expect(cancelBtn).toBeTruthy();
    fireEvent.focus(cancelBtn);
    expect(screen.getByRole('tooltip').textContent).toMatch(/Cancel|取消/);
    expect(screen.getByRole('tooltip').getAttribute('data-placement')).toBe('top');
    fireEvent.blur(cancelBtn);
    expect(cancelBtn.className).toContain('btn-icon');
    expect(cancelBtn.className).toContain('btn-danger');
    fireEvent.click(cancelBtn);
    expect(onCancelDownload).toHaveBeenCalledWith('qwen3.5-4b');
  });

  it('renders speed alongside downloaded and total bytes when speed is set in downloadState', () => {
    const { container } = render(
      <LocalModelCard
        card={mockCard}
        downloadState={{
          progress: 45,
          downloadedBytes: 1288490188,
          totalBytes: 2740937888,
          speed: '2.3 MB/s',
        }}
        activeFeatures={{ polish: false, translation: false, summary: false }}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDelete={vi.fn()}
        onApplyFeature={vi.fn()}
        t={defaultT}
      />
    );

    const statusMini = container.querySelector('.progress-status-mini');
    expect(statusMini?.textContent).toContain('2.3 MB/s');
    expect(statusMini?.textContent).toMatch(/Downloading|正在下载/);
  });

  it('renders filename and delete button when installed without path hint or apply buttons', () => {
    const onDelete = vi.fn();
    const installedCard: LocalLlmModelCardType = {
      ...mockCard,
      isInstalled: true,
      installedPath: '/models/Qwen3.5-4B-Q4_K_M.gguf',
      installedSizeBytes: 2740937888,
    };

    render(
      <LocalModelCard
        card={installedCard}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDelete={onDelete}
        t={defaultT}
      />
    );

    expect(screen.getByText(/Ready|已就绪/)).toBeTruthy();
    expect(screen.getByText('Qwen3.5-4B-Q4_K_M.gguf')).toBeTruthy();
    expect(screen.queryByText('/models/Qwen3.5-4B-Q4_K_M.gguf')).toBeNull();

    expect(screen.queryByRole('button', { name: /设为全部功能模型/i })).toBeNull();
    expect(screen.queryByRole('button', { name: /润色/i })).toBeNull();
    expect(screen.queryByRole('button', { name: /翻译/i })).toBeNull();
    expect(screen.queryByRole('button', { name: /摘要/i })).toBeNull();

    const deleteBtn = screen.getByRole('button', { name: /Delete|删除/i });
    expect(deleteBtn).toBeTruthy();
    fireEvent.focus(deleteBtn);
    expect(screen.getByRole('tooltip').textContent).toMatch(/Delete|删除/);
    expect(screen.getByRole('tooltip').getAttribute('data-placement')).toBe('top');
    fireEvent.blur(deleteBtn);
    expect(deleteBtn.className).toContain('btn-icon');
    expect(deleteBtn.className).toContain('btn-danger');
    fireEvent.click(deleteBtn);
    expect(onDelete).toHaveBeenCalledWith(installedCard);
  });

  it('renders Gemma 4 E2B model card with specs', () => {
    const gemmaCard: LocalLlmModelCardType = {
      id: 'gemma-4-e2b',
      name: 'Gemma 4 E2B',
      model: 'google/gemma-4-e2b',
      filename: 'gemma-4-E2B-it-Q4_K_M.gguf',
      description: 'settings.descriptions.gemma_4_e2b',
      backend: 'llama.cpp',
      contextWindow: 131072,
      maxOutputTokens: 4096,
      size: '~1.8 GB',
      parameters: '2B',
      quantization: 'Q4_K_M',
      modalities: ['text', 'image', 'audio', 'video'],
      languages: ['en', 'zh', 'ja'],
      capabilities: ['chat', 'reasoning', 'polish', 'summary', 'translate'],
      isRecommended: false,
      isInstalled: false,
      installedPath: null,
      installedSizeBytes: null,
      downloadUrl: 'https://example.com/gemma.gguf',
      downloadSizeBytes: 1932735283,
    };

    render(
      <LocalModelCard
        card={gemmaCard}
        activeFeatures={{ polish: false, translation: false, summary: false }}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDelete={vi.fn()}
        onApplyFeature={vi.fn()}
        t={defaultT}
      />
    );

    expect(screen.getByText('Gemma 4 E2B')).toBeTruthy();
    expect(screen.getByText('2B')).toBeTruthy();
    expect(screen.getByText('128K (131,072 tokens)')).toBeTruthy();
    expect(screen.getByText('~1.8 GB')).toBeTruthy();
    expect(screen.getByText('文本')).toBeTruthy();
    expect(screen.getByText('图像')).toBeTruthy();
    expect(screen.getByText('音频')).toBeTruthy();
    expect(screen.getByText('视频')).toBeTruthy();
    expect(screen.queryByText('长文总结')).toBeNull();
    expect(screen.queryByText('多语翻译')).toBeNull();
  });

  it('renders Qwen3 1.7B model card with specs', () => {
    const qwen3Card: LocalLlmModelCardType = {
      id: 'qwen3-1.7b',
      name: 'Qwen3 1.7B',
      model: 'Qwen/Qwen3-1.7B',
      filename: 'Qwen3-1.7B-Q4_K_M.gguf',
      description: 'settings.descriptions.qwen3_1_7b',
      backend: 'llama.cpp',
      contextWindow: 32768,
      maxOutputTokens: 4096,
      size: '~1.2 GB',
      parameters: '1.7B',
      quantization: 'Q4_K_M',
      modalities: ['text'],
      languages: ['zh', 'en', 'ja', 'ko'],
      capabilities: ['chat', 'reasoning', 'polish', 'summary', 'translate'],
      isRecommended: false,
      isInstalled: false,
      installedPath: null,
      installedSizeBytes: null,
      downloadUrl: 'https://example.com/qwen3.gguf',
      downloadSizeBytes: 1282439328,
    };

    render(
      <LocalModelCard
        card={qwen3Card}
        activeFeatures={{ polish: false, translation: false, summary: false }}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDelete={vi.fn()}
        onApplyFeature={vi.fn()}
        t={defaultT}
      />
    );

    expect(screen.getByText('Qwen3 1.7B')).toBeTruthy();
    expect(screen.getByText('1.7B')).toBeTruthy();
    expect(screen.getByText('32K (32,768 tokens)')).toBeTruthy();
    expect(screen.getByText('~1.2 GB')).toBeTruthy();
    expect(screen.getByText('文本')).toBeTruthy();
  });

  it('renders custom model with dash fallback when quantization is unknown', () => {
    const customCard: LocalLlmModelCardType = {
      id: 'custom-my-model',
      name: 'my-model',
      model: 'my-model',
      filename: 'my-model.gguf',
      description: 'settings.descriptions.custom_local_model',
      backend: 'llama.cpp',
      contextWindow: 131072,
      maxOutputTokens: 4096,
      size: '3.5 GB',
      parameters: null,
      quantization: null,
      modalities: ['text'],
      languages: ['auto'],
      capabilities: ['polish', 'summary', 'translate'],
      isRecommended: false,
      isInstalled: true,
      installedPath: '/models/my-model.gguf',
      installedSizeBytes: 3758096384,
      downloadUrl: null,
      downloadSizeBytes: null,
    };

    render(
      <LocalModelCard
        card={customCard}
        activeFeatures={{ polish: false, translation: false, summary: false }}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDelete={vi.fn()}
        onApplyFeature={vi.fn()}
        t={defaultT}
      />
    );

    expect(screen.getByText('my-model')).toBeTruthy();
    expect(screen.getByText('-')).toBeTruthy();
    expect(screen.queryByText('Q4_K_M')).toBeNull();
  });

  it('disables test button when model is not installed', () => {
    const onTest = vi.fn();
    render(
      <LocalModelCard
        card={mockCard}
        onTest={onTest}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDelete={vi.fn()}
        t={defaultT}
      />
    );

    const testBtn = screen.getByRole('button', {
      name: /(Test Connection|测试连接) Qwen3\.5 4B/i,
    }) as HTMLButtonElement;
    expect(testBtn.disabled).toBe(true);
    expect(testBtn.parentElement).not.toBeNull();
    if (testBtn.parentElement) {
      fireEvent.focus(testBtn.parentElement);
      expect(screen.getByRole('tooltip').textContent).toMatch(
        /Download and install model first to test|需先下载安装模型后方可测试/
      );
      fireEvent.blur(testBtn.parentElement);
    }
    fireEvent.click(testBtn);
    expect(onTest).not.toHaveBeenCalled();
  });

  it('enables test button when model is installed and triggers onTest on click', () => {
    const onTest = vi.fn();
    const installedCard: LocalLlmModelCardType = {
      ...mockCard,
      isInstalled: true,
      installedPath: '/models/qwen3.5-4b.gguf',
    };
    render(
      <LocalModelCard
        card={installedCard}
        onTest={onTest}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDelete={vi.fn()}
        t={defaultT}
      />
    );

    const testBtn = screen.getByRole('button', {
      name: /(Test Connection|测试连接) Qwen3\.5 4B/i,
    }) as HTMLButtonElement;
    expect(testBtn.disabled).toBe(false);
    fireEvent.focus(testBtn);
    expect(screen.getByRole('tooltip').textContent).toMatch(/Test Connection|测试连接/);
    fireEvent.blur(testBtn);
    fireEvent.click(testBtn);
    expect(onTest).toHaveBeenCalledWith(installedCard);
  });

  it('renders loading state when model test is in progress', () => {
    const installedCard: LocalLlmModelCardType = {
      ...mockCard,
      isInstalled: true,
      installedPath: '/models/qwen3.5-4b.gguf',
    };
    render(
      <LocalModelCard
        card={installedCard}
        testState={{ status: 'loading' }}
        onTest={vi.fn()}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDelete={vi.fn()}
        t={defaultT}
      />
    );

    const testBtn = screen.getByRole('button', {
      name: /(Test Connection|测试连接) Qwen3\.5 4B/i,
    }) as HTMLButtonElement;
    expect(testBtn.disabled).toBe(true);
    expect(testBtn.classList.contains('is-loading')).toBe(true);
    expect(testBtn.parentElement).not.toBeNull();
    if (testBtn.parentElement) {
      fireEvent.focus(testBtn.parentElement);
      expect(screen.getByRole('tooltip').textContent).toMatch(/Generating\.\.\.|正在生成\.\.\./);
      fireEvent.blur(testBtn.parentElement);
    }
  });

  it('renders speed badge and checkmark tooltip on test success', () => {
    const installedCard: LocalLlmModelCardType = {
      ...mockCard,
      isInstalled: true,
      installedPath: '/models/qwen3.5-4b.gguf',
    };
    render(
      <LocalModelCard
        card={installedCard}
        testState={{ status: 'success', speed: 28.5 }}
        onTest={vi.fn()}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDelete={vi.fn()}
        t={defaultT}
      />
    );

    const speedBadge = screen.getByTestId('local-model-speed-qwen3.5-4b');
    expect(speedBadge.textContent).toBe('28.5 t/s');

    const testBtn = screen.getByRole('button', { name: /(Test Connection|测试连接) Qwen3\.5 4B/i });
    expect(testBtn.classList.contains('btn-feedback-success')).toBe(true);
    fireEvent.focus(testBtn);
    expect(screen.getByRole('tooltip').textContent).toMatch(
      /✓ (Inference successful|推理成功) \(28\.5 t\/s\)/
    );
    fireEvent.blur(testBtn);
  });

  it('renders error state and error tooltip on test failure without speed badge', () => {
    const installedCard: LocalLlmModelCardType = {
      ...mockCard,
      isInstalled: true,
      installedPath: '/models/qwen3.5-4b.gguf',
    };
    render(
      <LocalModelCard
        card={installedCard}
        testState={{ status: 'error', error: 'llama.cpp out of memory' }}
        onTest={vi.fn()}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDelete={vi.fn()}
        t={defaultT}
      />
    );

    expect(screen.queryByTestId('local-model-speed-qwen3.5-4b')).toBeNull();
    const testBtn = screen.getByRole('button', { name: /(Test Connection|测试连接) Qwen3\.5 4B/i });
    expect(testBtn.classList.contains('btn-feedback-error')).toBe(true);
    fireEvent.focus(testBtn);
    expect(screen.getByRole('tooltip').textContent).toBe('✕ llama.cpp out of memory');
    fireEvent.blur(testBtn);
  });

  it('disables test button when another model is testing', () => {
    const installedCard: LocalLlmModelCardType = {
      ...mockCard,
      isInstalled: true,
      installedPath: '/models/qwen3.5-4b.gguf',
    };
    render(
      <LocalModelCard
        card={installedCard}
        isAnyTesting={true}
        testState={{ status: 'idle' }}
        onTest={vi.fn()}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDelete={vi.fn()}
        t={defaultT}
      />
    );

    const testBtn = screen.getByRole('button', {
      name: /(Test Connection|测试连接) Qwen3\.5 4B/i,
    }) as HTMLButtonElement;
    expect(testBtn.disabled).toBe(true);
  });

  it('renders interrupted download chip and resume tooltip when download was interrupted', () => {
    const interruptedCard: LocalLlmModelCardType = {
      ...mockCard,
      isInstalled: false,
      interruptedDownload: {
        modelId: mockCard.id,
        downloadedBytes: 1370468944,
        totalBytes: 2740937888,
        percentage: 50,
      },
    };

    const { container } = render(
      <LocalModelCard
        card={interruptedCard}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDelete={vi.fn()}
        t={defaultT}
      />
    );

    const chip = container.querySelector('.model-status-interrupted');
    expect(chip).toBeTruthy();
    expect(chip?.textContent).toContain('50%');

    const downloadBtn = screen.getByRole('button', { name: /Resume download Qwen3.5 4B/i });
    expect(downloadBtn).toBeTruthy();
    fireEvent.focus(downloadBtn);
    expect(screen.getByRole('tooltip').textContent).toContain('50%');
    fireEvent.blur(downloadBtn);
  });

  it('renders discard button and fires onDiscardDownload on click', () => {
    const interruptedCard: LocalLlmModelCardType = {
      ...mockCard,
      isInstalled: false,
      interruptedDownload: {
        modelId: mockCard.id,
        downloadedBytes: 1370468944,
        totalBytes: 2740937888,
        percentage: 50,
      },
    };
    const onDiscardDownload = vi.fn();

    render(
      <LocalModelCard
        card={interruptedCard}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDelete={vi.fn()}
        onDiscardDownload={onDiscardDownload}
        t={defaultT}
      />
    );

    const discardBtn = screen.getByRole('button', {
      name: /Discard incomplete download Qwen3.5 4B/i,
    });
    expect(discardBtn).toBeTruthy();
    fireEvent.click(discardBtn);
    expect(onDiscardDownload).toHaveBeenCalledWith(interruptedCard);
  });

  it('renders grouped family card with multiple version rows and partial status', () => {
    const onDownload = vi.fn();
    const onDelete = vi.fn();
    const onTest = vi.fn();

    const mockIndex2b: LocalLlmModelCardType = {
      ...mockCard,
      id: 'index-translate-2b',
      name: 'Index-Translate 2B',
      groupId: 'index-translate',
      versionLabel: '2B Q4_K_M',
      size: '~1.3 GB',
      capabilities: ['translate'],
      isInstalled: false,
    };

    const mockIndex9b: LocalLlmModelCardType = {
      ...mockCard,
      id: 'index-translate-9b',
      name: 'Index-Translate 9B',
      groupId: 'index-translate',
      versionLabel: '9B Q4_K_M',
      size: '~5.5 GB',
      capabilities: ['translate'],
      isInstalled: true,
    };

    render(
      <LocalModelCard
        cards={[mockIndex2b, mockIndex9b]}
        onDownload={onDownload}
        onCancelDownload={vi.fn()}
        onDelete={onDelete}
        onTest={onTest}
        t={defaultT}
      />
    );

    // Family header displays Index-Translate and partial install status
    expect(screen.getByText('Index-Translate')).toBeTruthy();
    expect(screen.getByText('1/2 Installed')).toBeTruthy();

    // Both version rows are present
    expect(screen.getByText('2B Q4_K_M')).toBeTruthy();
    expect(screen.getByText('9B Q4_K_M')).toBeTruthy();
    expect(screen.getByText('~1.3 GB')).toBeTruthy();
    expect(screen.getByText('~5.5 GB')).toBeTruthy();

    // 2B has download button
    const downloadBtn = screen.getByRole('button', { name: /Download Index-Translate 2B/i });
    fireEvent.click(downloadBtn);
    expect(onDownload).toHaveBeenCalledWith(mockIndex2b);

    // 9B has delete button and test button
    const deleteBtn = screen.getByRole('button', { name: /Delete Index-Translate 9B/i });
    fireEvent.click(deleteBtn);
    expect(onDelete).toHaveBeenCalledWith(mockIndex9b);

    const testBtn = screen.getByRole('button', { name: /Test Connection Index-Translate 9B/i });
    fireEvent.click(testBtn);
    expect(onTest).toHaveBeenCalledWith(mockIndex9b);

    // Renders official Index-Translate logo
    expect(screen.getByAltText('Index-Translate')).toBeTruthy();
  });

  it('renders official brand logos for MiniCPM5 and Hunyuan-MT (Hy-MT3)', () => {
    const mockMiniCpm: LocalLlmModelCardType = {
      ...mockCard,
      id: 'minicpm5-2b',
      name: 'MiniCPM5 2B',
      model: 'openbmb/MiniCPM5-2B',
      filename: 'MiniCPM5-2B-Q4_K_M.gguf',
      groupId: 'minicpm5',
      versionLabel: '2B Q4_K_M',
      modalities: ['text'],
      isRecommended: false,
    };

    const { rerender } = render(
      <LocalModelCard
        card={mockMiniCpm}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDelete={vi.fn()}
        t={defaultT}
      />
    );
    expect(screen.getByAltText('MiniCPM')).toBeTruthy();

    const mockHyMt3_1_8b: LocalLlmModelCardType = {
      ...mockCard,
      id: 'hy-mt3-1.8b',
      name: 'Hy-MT3 1.8B',
      model: 'tencent/Hy-MT3-1.8B',
      filename: 'Hy-MT3-1.8B-Q4_K_M.gguf',
      description: 'settings.descriptions.hy_mt3_1_8b',
      groupId: 'hunyuan-mt',
      versionLabel: '1.8B Q4_K_M (Hy-MT3)',
      capabilities: ['translate'],
      modalities: ['text'],
      contextWindow: 8192,
      isRecommended: true,
    };
    const mockHyMt3_7b: LocalLlmModelCardType = {
      ...mockHyMt3_1_8b,
      id: 'hy-mt3-7b',
      name: 'Hy-MT3 7B',
      model: 'tencent/Hy-MT3-7B',
      filename: 'Hy-MT3-7B-Q4_K_M.gguf',
      description: 'settings.descriptions.hy_mt3_7b',
      versionLabel: '7B Q4_K_M (Hy-MT3)',
      isRecommended: false,
    };

    rerender(
      <LocalModelCard
        cards={[mockHyMt3_1_8b, mockHyMt3_7b]}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDelete={vi.fn()}
        t={defaultT}
      />
    );
    expect(screen.getByText('Hunyuan-MT')).toBeTruthy();
    expect(screen.getByAltText('Hunyuan-MT')).toBeTruthy();
    // Grouped card preserves recommended badge, shared context window, and recommended description
    expect(screen.getByText('Recommended')).toBeTruthy();
    expect(screen.getByText('8K')).toBeTruthy();
    expect(screen.getByText('settings.descriptions.hy_mt3_1_8b')).toBeTruthy();

    // Grouped family picks recommended model's description even when it is not models[0]
    rerender(
      <LocalModelCard
        cards={[
          {
            ...mockCard,
            id: 'qwen3.5-2b',
            name: 'Qwen3.5 2B',
            description: 'settings.descriptions.qwen3_5_2b',
            groupId: 'qwen3.5',
            versionLabel: '2B Q4_K_M',
            isRecommended: false,
          },
          {
            ...mockCard,
            id: 'qwen3.5-4b',
            name: 'Qwen3.5 4B',
            description: 'settings.descriptions.qwen3_5_4b',
            groupId: 'qwen3.5',
            versionLabel: '4B Q4_K_M',
            isRecommended: true,
          },
        ]}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDelete={vi.fn()}
        t={defaultT}
      />
    );
    expect(screen.getByText('settings.descriptions.qwen3_5_4b')).toBeTruthy();
    expect(screen.getByText('Recommended')).toBeTruthy();

    // Opus-MT falls back to generic translation icon
    rerender(
      <LocalModelCard
        card={{
          ...mockCard,
          id: 'opus-mt-en-zh',
          name: 'Opus-MT (EN -> ZH)',
          groupId: 'opus-mt',
          backend: 'onnx-nmt',
          capabilities: ['translate'],
        }}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDelete={vi.fn()}
        t={defaultT}
      />
    );
    expect(screen.queryByRole('img')).toBeNull();

    // Custom GGUF falls back to Cpu icon (no brand img)
    rerender(
      <LocalModelCard
        card={{
          ...mockCard,
          id: 'custom-my-local-model',
          name: 'my-local-model',
          model: 'my-local-model',
          filename: 'my-local-model.gguf',
          groupId: null,
          backend: 'llama.cpp',
          capabilities: ['chat', 'polish', 'summary', 'translate'],
          isRecommended: false,
        }}
        onDownload={vi.fn()}
        onCancelDownload={vi.fn()}
        onDelete={vi.fn()}
        t={defaultT}
      />
    );
    expect(screen.queryByRole('img')).toBeNull();
  });
});
