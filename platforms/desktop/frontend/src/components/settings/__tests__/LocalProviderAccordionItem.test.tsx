import { act, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createLlmSettings } from '../../../services/llm/state';
import {
  completeLlm,
  importLocalLlmFile,
  listLocalLlmCards,
  listLocalNmtCards,
  testLocalNmtModel,
} from '../../../services/tauri/llm';
import { openDialog } from '../../../services/tauri/platform/dialog';
import { useModelDownloadStore } from '../../../stores/modelDownloadStore';
import type { LlmAssistantConfig } from '../../../types/config';
import type { LlmCompletionResponse } from '../../../types/llm';
import { LocalProviderAccordionItem } from '../llm/LocalProviderAccordionItem';

vi.mock('../../../services/tauri/llm', () => ({
  listLocalLlmCards: vi.fn().mockResolvedValue({ modelsDir: '/test/models', cards: [] }),
  listLocalNmtCards: vi.fn().mockResolvedValue({ modelsDir: '/test/models', cards: [] }),
  testLocalNmtModel: vi.fn().mockResolvedValue('test translation'),
  completeLlm: vi.fn().mockImplementation(async () => ({
    text: 'test response',
    usage: {
      completionTokens: 30,
      promptTokens: 10,
      totalTokens: 40,
      cachedInputTokens: 0,
      cacheCreationInputTokens: 0,
      reasoningTokens: 0,
    },
    execution: {
      requestedFormat: 'text',
      appliedFormat: 'text',
      warnings: [],
      attempts: 1,
    },
  })),
  importLocalLlmFile: vi.fn().mockResolvedValue('/test/models/custom-model.gguf'),
}));

vi.mock('../../../services/tauri/app', () => ({
  downloadPresetModel: vi.fn(),
  cancelDownload: vi.fn(),
  deletePresetModel: vi.fn(),
  cleanInterruptedDownload: vi.fn().mockResolvedValue(true),
}));

vi.mock('../../../services/tauri/platform/dialog', () => ({
  openDialog: vi.fn(),
}));

vi.mock('../../../stores/configStore', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../../stores/configStore')>();
  return {
    ...actual,
    useConfigStore: Object.assign(
      (
        selector: (state: {
          config: { githubMirror: string; huggingfaceMirror: string };
        }) => unknown
      ) => selector({ config: { githubMirror: 'direct', huggingfaceMirror: 'direct' } }),
      {
        getState: () => ({
          config: { githubMirror: 'direct', huggingfaceMirror: 'direct' },
        }),
      }
    ),
  };
});

const mockConfirm = vi.fn().mockResolvedValue(true);
const mockCheckboxConfirm = vi.fn().mockResolvedValue({ confirmed: true, checked: false });
const mockShowError = vi.fn().mockResolvedValue(undefined);

vi.mock('../../../stores/dialogStore', () => ({
  useDialogStore: (
    selector: (state: {
      confirm: typeof mockConfirm;
      checkboxConfirm: typeof mockCheckboxConfirm;
      alert: (opts: unknown) => Promise<void>;
      showError: typeof mockShowError;
    }) => unknown
  ) =>
    selector({
      confirm: mockConfirm,
      checkboxConfirm: mockCheckboxConfirm,
      alert: vi.fn().mockResolvedValue(undefined),
      showError: mockShowError,
    }),
}));

const mockConfig: LlmAssistantConfig = {
  llmSettings: createLlmSettings(),
};

const createMockCompletionResponse = (completionTokens = 30): LlmCompletionResponse => ({
  text: '你好！我是 Qwen 模型。',
  usage: {
    promptTokens: 10,
    completionTokens,
    totalTokens: 10 + completionTokens,
    cachedInputTokens: 0,
    cacheCreationInputTokens: 0,
    reasoningTokens: 0,
  },
  execution: {
    requestedFormat: 'text',
    appliedFormat: 'text',
    warnings: [],
    attempts: 1,
  },
});

const mockInstalledCard = {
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
  isInstalled: true,
  installedPath: '/test/models/Qwen3.5-4B-Q4_K_M.gguf',
  installedSizeBytes: 2740937888,
  downloadUrl: null,
  downloadSizeBytes: null,
};

describe('LocalProviderAccordionItem', () => {
  const defaultT = (key: string, options?: Record<string, unknown>) =>
    (options?.defaultValue as string) || key;

  beforeEach(() => {
    vi.clearAllMocks();
    useModelDownloadStore.setState({ downloads: {} });
  });
  it('renders import GGUF and refresh buttons with project unified Tooltip instead of title', () => {
    render(
      <LocalProviderAccordionItem
        config={mockConfig}
        isOpen={true}
        onToggle={vi.fn()}
        applyLlmSettings={vi.fn()}
        t={defaultT}
      />
    );

    const importBtn = screen.getByRole('button', { name: /Import Local GGUF|导入本地 GGUF/i });
    expect(importBtn).toBeTruthy();
    expect(importBtn.getAttribute('title')).toBeNull();
    fireEvent.focus(importBtn);
    expect(screen.getByRole('tooltip').textContent).toMatch(
      /Import existing local GGUF model files|导入本地已有的 GGUF 格式模型文件/
    );
    expect(screen.getByRole('tooltip').getAttribute('data-placement')).toBe('top');
    fireEvent.blur(importBtn);

    const refreshBtn = screen.getByRole('button', { name: /Refresh|刷新/i });
    expect(refreshBtn).toBeTruthy();
    expect(refreshBtn.getAttribute('title')).toBeNull();
    fireEvent.focus(refreshBtn);
    expect(screen.getByRole('tooltip').textContent).toMatch(/Refresh|刷新/);
    expect(screen.getByRole('tooltip').getAttribute('data-placement')).toBe('top');
    fireEvent.blur(refreshBtn);
  });

  it('calls openDialog and importLocalLlmFile when importing custom GGUF', async () => {
    vi.mocked(openDialog).mockResolvedValue('/downloads/custom-model.gguf');

    render(
      <LocalProviderAccordionItem
        config={mockConfig}
        isOpen={true}
        onToggle={vi.fn()}
        applyLlmSettings={vi.fn()}
        t={defaultT}
      />
    );

    const importBtn = screen.getByRole('button', { name: /Import Local GGUF|导入本地 GGUF/i });
    fireEvent.click(importBtn);

    await vi.waitFor(() => {
      expect(openDialog).toHaveBeenCalled();
      expect(importLocalLlmFile).toHaveBeenCalledWith('/downloads/custom-model.gguf');
      expect(listLocalLlmCards).toHaveBeenCalled();
    });
  });

  it('triggers NMT connection test with testLocalNmtModel and displays speed badge', async () => {
    const mockNmtCard = {
      ...mockInstalledCard,
      id: 'opus-mt-en-zh',
      name: 'Opus-MT (EN -> ZH)',
      backend: 'onnx-nmt',
      capabilities: ['translate'],
    };

    vi.mocked(listLocalNmtCards).mockResolvedValue({
      modelsDir: '/test/models',
      cards: [mockNmtCard],
    });
    let currentTime = 1000;
    const perfNowSpy = vi.spyOn(performance, 'now').mockImplementation(() => currentTime);

    vi.mocked(testLocalNmtModel).mockImplementationOnce(async () => {
      currentTime = 2000; // 1 second elapsed
      return '你好，世界！';
    });

    render(
      <LocalProviderAccordionItem
        config={mockConfig}
        isOpen={true}
        onToggle={vi.fn()}
        applyLlmSettings={vi.fn()}
        t={defaultT}
      />
    );

    const nmtTab = screen.getByRole('tab', { name: /Translation Model|翻译模型/i });
    fireEvent.click(nmtTab);

    await vi.waitFor(() => {
      const btn = screen.getByRole('button', {
        name: /(Test Connection|测试连接) Opus-MT \(EN -> ZH\)/i,
      }) as HTMLButtonElement;
      expect(btn.disabled).toBe(false);
    });

    const testBtn = screen.getByRole('button', {
      name: /(Test Connection|测试连接) Opus-MT \(EN -> ZH\)/i,
    });
    await act(async () => {
      fireEvent.click(testBtn);
    });

    await vi.waitFor(() => {
      expect(testLocalNmtModel).toHaveBeenCalledWith('opus-mt-en-zh', 'Hello, world!');
      const speedBadge = screen.getByTestId('local-model-speed-opus-mt-en-zh');
      expect(speedBadge.textContent).toBe('6 t/s');
    });

    perfNowSpy.mockRestore();
  });

  it('renders LLM and NMT subtabs and toggles between them', async () => {
    const mockNmtCard = {
      ...mockInstalledCard,
      id: 'opus-mt-en-zh',
      name: 'Opus-MT (EN -> ZH)',
      backend: 'onnx-nmt',
      capabilities: ['translate'],
    };

    vi.mocked(listLocalNmtCards).mockResolvedValue({
      modelsDir: '/test/models',
      cards: [mockNmtCard],
    });

    render(
      <LocalProviderAccordionItem
        config={mockConfig}
        isOpen={true}
        onToggle={vi.fn()}
        applyLlmSettings={vi.fn()}
        t={defaultT}
      />
    );

    const llmTab = screen.getByRole('tab', {
      name: /General LLMs|Large Language Model|大语言模型/i,
    });
    const nmtTab = screen.getByRole('tab', { name: /Translation Model|翻译模型/i });
    expect(llmTab).toBeTruthy();
    expect(nmtTab).toBeTruthy();

    fireEvent.click(nmtTab);
    await vi.waitFor(() => {
      expect(screen.getByText('Opus-MT (EN -> ZH)')).toBeTruthy();
    });
  });

  it('aggregates GGUF and ONNX translation models into grouped family cards under NMT tab', async () => {
    const mockIndex2b = {
      ...mockInstalledCard,
      id: 'index-translate-2b',
      name: 'Index-Translate 2B',
      groupId: 'index-translate',
      versionLabel: '2B Q4_K_M',
      backend: 'llama.cpp',
      capabilities: ['translate'],
    };
    const mockIndex9b = {
      ...mockInstalledCard,
      id: 'index-translate-9b',
      name: 'Index-Translate 9B',
      groupId: 'index-translate',
      versionLabel: '9B Q4_K_M',
      backend: 'llama.cpp',
      capabilities: ['translate'],
    };
    const mockOpusEnZh = {
      ...mockInstalledCard,
      id: 'opus-mt-en-zh',
      name: 'Opus-MT (EN -> ZH)',
      groupId: 'opus-mt',
      versionLabel: 'EN -> ZH',
      backend: 'onnx-nmt',
      capabilities: ['translate'],
    };

    vi.mocked(listLocalLlmCards).mockResolvedValue({
      modelsDir: '/test/models',
      cards: [mockInstalledCard, mockIndex2b, mockIndex9b],
    });
    vi.mocked(listLocalNmtCards).mockResolvedValue({
      modelsDir: '/test/models',
      cards: [mockOpusEnZh],
    });

    render(
      <LocalProviderAccordionItem
        config={mockConfig}
        isOpen={true}
        onToggle={vi.fn()}
        applyLlmSettings={vi.fn()}
        t={defaultT}
      />
    );

    // Under General LLMs tab, Index-Translate should NOT appear
    expect(screen.getByText('Qwen3.5 4B')).toBeTruthy();
    expect(screen.queryByText('Index-Translate')).toBeNull();

    // Switch to Translation Models tab
    const nmtTab = screen.getByRole('tab', { name: /Translation Model|翻译模型/i });
    fireEvent.click(nmtTab);

    await vi.waitFor(() => {
      // Grouped family cards appear
      expect(screen.getByText('Index-Translate')).toBeTruthy();
      expect(screen.getByText('2B Q4_K_M')).toBeTruthy();
      expect(screen.getByText('9B Q4_K_M')).toBeTruthy();
      expect(screen.getByText('Opus-MT (EN -> ZH)')).toBeTruthy();
    });
  });

  it('routes GGUF translation specialist connection test to translation prompt in completeLlm', async () => {
    const mockInstalledIndex2b = {
      id: 'index-translate-2b',
      name: 'Index-Translate 2B',
      model: 'IndexTeam/Index-Translate-2B',
      filename: 'Index-Translate-2B.Q4_K_M.gguf',
      description: 'settings.descriptions.index_translate_2b',
      backend: 'llama.cpp',
      contextWindow: 32768,
      maxOutputTokens: 4096,
      size: '~1.3 GB',
      parameters: '2B',
      quantization: 'Q4_K_M',
      groupId: 'index-translate',
      versionLabel: '2B Q4_K_M',
      modalities: ['text'],
      languages: ['zh', 'en'],
      capabilities: ['translate'],
      isRecommended: true,
      isInstalled: true,
      installedPath: '/test/models/Index-Translate-2B.Q4_K_M.gguf',
      installedSizeBytes: 1312164352,
      downloadUrl: null,
      downloadSizeBytes: null,
    };

    vi.mocked(listLocalLlmCards).mockResolvedValue({
      modelsDir: '/test/models',
      cards: [mockInstalledIndex2b],
    });
    vi.mocked(listLocalNmtCards).mockResolvedValue({
      modelsDir: '/test/models',
      cards: [],
    });

    render(
      <LocalProviderAccordionItem
        config={mockConfig}
        isOpen={true}
        onToggle={vi.fn()}
        applyLlmSettings={vi.fn()}
        t={defaultT}
      />
    );

    // Switch to Translation Models tab
    const nmtTab = screen.getByRole('tab', { name: /Translation Model|翻译模型/i });
    fireEvent.click(nmtTab);

    await vi.waitFor(() => {
      expect(screen.getByText('Index-Translate 2B')).toBeTruthy();
    });

    const testBtn = screen.getByRole('button', {
      name: /(Test Connection|测试连接) Index-Translate 2B/i,
    });
    await act(async () => {
      fireEvent.click(testBtn);
    });

    await vi.waitFor(() => {
      expect(completeLlm).toHaveBeenCalledWith(
        expect.objectContaining({
          config: expect.objectContaining({
            provider: 'local',
            model: 'IndexTeam/Index-Translate-2B',
          }),
          input: 'Translate the following text into Chinese:\nHello, world!',
          source: 'connection_test',
        })
      );
    });
  });

  it('does not render legacy global inference test section even when models are installed', async () => {
    vi.mocked(listLocalLlmCards).mockResolvedValueOnce({
      modelsDir: '/test/models',
      cards: [mockInstalledCard],
    });

    render(
      <LocalProviderAccordionItem
        config={mockConfig}
        isOpen={true}
        onToggle={vi.fn()}
        applyLlmSettings={vi.fn()}
        t={defaultT}
      />
    );

    await vi.waitFor(() => {
      expect(screen.getByText('Qwen3.5 4B')).toBeTruthy();
    });

    expect(screen.queryByText('settings.llm.test_connection_title')).toBeNull();
    expect(screen.queryByText('推理测试')).toBeNull();
    expect(screen.queryByText('运行推理测试')).toBeNull();
  });

  it('triggers per-model connection test with completeLlm, displays speed badge and does not output model text', async () => {
    vi.mocked(listLocalLlmCards).mockResolvedValueOnce({
      modelsDir: '/test/models',
      cards: [mockInstalledCard],
    });

    let currentTime = 1000;
    const perfNowSpy = vi.spyOn(performance, 'now').mockImplementation(() => currentTime);

    vi.mocked(completeLlm).mockImplementationOnce(async () => {
      currentTime = 2200; // 1.2s duration: 30 tokens / 1.2s = 25 t/s
      return createMockCompletionResponse(30);
    });
    render(
      <LocalProviderAccordionItem
        config={mockConfig}
        isOpen={true}
        onToggle={vi.fn()}
        applyLlmSettings={vi.fn()}
        t={defaultT}
      />
    );

    await vi.waitFor(() => {
      const btn = screen.getByRole('button', {
        name: /(Test Connection|测试连接) Qwen3\.5 4B/i,
      }) as HTMLButtonElement;
      expect(btn.disabled).toBe(false);
    });

    const testBtn = screen.getByRole('button', { name: /(Test Connection|测试连接) Qwen3\.5 4B/i });
    await act(async () => {
      fireEvent.click(testBtn);
    });

    await vi.waitFor(() => {
      expect(completeLlm).toHaveBeenCalledWith({
        config: {
          provider: 'local',
          strategy: 'local',
          model: 'Qwen/Qwen3.5-4B',
          baseUrl: '',
          apiKey: '',
          temperature: 0.7,
        },
        input: '你好，请用一句话做自我介绍。',
        source: 'connection_test',
      });
      const speedBadge = screen.getByTestId('local-model-speed-qwen3.5-4b');
      expect(speedBadge.textContent).toBe('25 t/s');
    });

    // Verify model response text is NOT rendered in the UI
    expect(screen.queryByText('你好！我是 Qwen 模型。')).toBeNull();

    const updatedBtn = screen.getByRole('button', {
      name: /(Test Connection|测试连接) Qwen3\.5 4B/i,
    });
    fireEvent.focus(updatedBtn);
    expect(screen.getByRole('tooltip').textContent).toMatch(
      /✓ (Inference successful|推理成功) \(25 t\/s\)/
    );
    fireEvent.blur(updatedBtn);

    perfNowSpy.mockRestore();
  });

  it('handles model test failure by showing error state without speed badge or model text', async () => {
    vi.mocked(listLocalLlmCards).mockResolvedValueOnce({
      modelsDir: '/test/models',
      cards: [mockInstalledCard],
    });

    vi.mocked(completeLlm).mockRejectedValueOnce(new Error('GPU out of memory'));

    render(
      <LocalProviderAccordionItem
        config={mockConfig}
        isOpen={true}
        onToggle={vi.fn()}
        applyLlmSettings={vi.fn()}
        t={defaultT}
      />
    );

    await vi.waitFor(() => {
      const btn = screen.getByRole('button', {
        name: /(Test Connection|测试连接) Qwen3\.5 4B/i,
      }) as HTMLButtonElement;
      expect(btn.disabled).toBe(false);
    });

    const testBtn = screen.getByRole('button', { name: /(Test Connection|测试连接) Qwen3\.5 4B/i });
    await act(async () => {
      fireEvent.click(testBtn);
    });

    await vi.waitFor(() => {
      const updatedBtn = screen.getByRole('button', {
        name: /(Test Connection|测试连接) Qwen3\.5 4B/i,
      });
      expect(updatedBtn.classList.contains('btn-feedback-error')).toBe(true);
      fireEvent.focus(updatedBtn);
      expect(screen.getByRole('tooltip').textContent).toBe('✕ GPU out of memory');
      fireEvent.blur(updatedBtn);
    });

    expect(screen.queryByTestId('local-model-speed-qwen3.5-4b')).toBeNull();
    expect(screen.queryByText('GPU out of memory')).toBeNull();
  });

  it('resets button status to idle after 3500ms while retaining speed badge', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    vi.mocked(listLocalLlmCards).mockResolvedValueOnce({
      modelsDir: '/test/models',
      cards: [mockInstalledCard],
    });

    vi.mocked(completeLlm).mockResolvedValueOnce(createMockCompletionResponse(30));

    render(
      <LocalProviderAccordionItem
        config={mockConfig}
        isOpen={true}
        onToggle={vi.fn()}
        applyLlmSettings={vi.fn()}
        t={defaultT}
      />
    );

    await vi.waitFor(() => {
      const btn = screen.getByRole('button', {
        name: /(Test Connection|测试连接) Qwen3\.5 4B/i,
      }) as HTMLButtonElement;
      expect(btn.disabled).toBe(false);
    });

    const testBtn = screen.getByRole('button', { name: /(Test Connection|测试连接) Qwen3\.5 4B/i });
    await act(async () => {
      fireEvent.click(testBtn);
    });

    await vi.waitFor(() => {
      const btn = screen.getByRole('button', { name: /(Test Connection|测试连接) Qwen3\.5 4B/i });
      expect(btn.classList.contains('btn-feedback-success')).toBe(true);
    });

    // Advance timer past 3500ms
    act(() => {
      vi.advanceTimersByTime(3500);
    });

    await vi.waitFor(() => {
      const btn = screen.getByRole('button', { name: /(Test Connection|测试连接) Qwen3\.5 4B/i });
      expect(btn.classList.contains('btn-feedback-success')).toBe(false);
      expect(screen.getByTestId('local-model-speed-qwen3.5-4b')).toBeTruthy();
    });

    vi.useRealTimers();
  });

  it('cleans up test state when model is deleted', async () => {
    vi.mocked(listLocalLlmCards)
      .mockResolvedValueOnce({
        modelsDir: '/test/models',
        cards: [mockInstalledCard],
      })
      .mockResolvedValueOnce({
        modelsDir: '/test/models',
        cards: [],
      });

    vi.mocked(completeLlm).mockResolvedValueOnce(createMockCompletionResponse(30));

    render(
      <LocalProviderAccordionItem
        config={mockConfig}
        isOpen={true}
        onToggle={vi.fn()}
        applyLlmSettings={vi.fn()}
        t={defaultT}
      />
    );

    await vi.waitFor(() => {
      const btn = screen.getByRole('button', {
        name: /(Test Connection|测试连接) Qwen3\.5 4B/i,
      }) as HTMLButtonElement;
      expect(btn.disabled).toBe(false);
    });

    const testBtn = screen.getByRole('button', { name: /(Test Connection|测试连接) Qwen3\.5 4B/i });
    await act(async () => {
      fireEvent.click(testBtn);
    });

    await vi.waitFor(() => {
      expect(screen.getByTestId('local-model-speed-qwen3.5-4b')).toBeTruthy();
    });

    // Delete the model
    const deleteBtn = screen.getByRole('button', { name: /(Delete|删除) Qwen3\.5 4B/i });
    await act(async () => {
      fireEvent.click(deleteBtn);
    });

    await vi.waitFor(() => {
      expect(screen.queryByTestId('local-model-speed-qwen3.5-4b')).toBeNull();
    });
  });

  it('resumes download directly without prompt when downloading an interrupted model', async () => {
    const { cleanInterruptedDownload, downloadPresetModel } = await import(
      '../../../services/tauri/app'
    );

    const interruptedCard = {
      ...mockInstalledCard,
      isInstalled: false,
      installedPath: null,
      installedSizeBytes: null,
      interruptedDownload: {
        modelId: 'qwen3.5-4b',
        downloadedBytes: 1370468944,
        totalBytes: 2740937888,
        percentage: 50,
      },
    };

    vi.mocked(listLocalLlmCards).mockResolvedValueOnce({
      modelsDir: '/test/models',
      cards: [interruptedCard],
    });

    render(
      <LocalProviderAccordionItem
        config={mockConfig}
        isOpen={true}
        onToggle={vi.fn()}
        applyLlmSettings={vi.fn()}
        t={defaultT}
      />
    );

    await vi.waitFor(() => {
      expect(screen.getByText(/Paused \(50%\)/)).toBeTruthy();
    });

    const downloadBtn = screen.getByRole('button', { name: /Resume download Qwen3.5 4B/i });
    await act(async () => {
      fireEvent.click(downloadBtn);
    });

    expect(mockCheckboxConfirm).not.toHaveBeenCalled();
    expect(cleanInterruptedDownload).not.toHaveBeenCalled();
    expect(downloadPresetModel).toHaveBeenCalledWith(
      expect.objectContaining({ modelId: 'qwen3.5-4b' })
    );
  });

  it('cleans interrupted download when discard button is clicked and confirmed', async () => {
    const { cleanInterruptedDownload, downloadPresetModel } = await import(
      '../../../services/tauri/app'
    );
    mockConfirm.mockResolvedValueOnce(true);

    const interruptedCard = {
      ...mockInstalledCard,
      isInstalled: false,
      installedPath: null,
      installedSizeBytes: null,
      interruptedDownload: {
        modelId: 'qwen3.5-4b',
        downloadedBytes: 1370468944,
        totalBytes: 2740937888,
        percentage: 50,
      },
    };

    vi.mocked(listLocalLlmCards).mockResolvedValueOnce({
      modelsDir: '/test/models',
      cards: [interruptedCard],
    });

    render(
      <LocalProviderAccordionItem
        config={mockConfig}
        isOpen={true}
        onToggle={vi.fn()}
        applyLlmSettings={vi.fn()}
        t={defaultT}
      />
    );

    await vi.waitFor(() => {
      expect(screen.getByText(/Paused \(50%\)/)).toBeTruthy();
    });

    const discardBtn = screen.getByRole('button', {
      name: /Discard incomplete download Qwen3.5 4B/i,
    });
    await act(async () => {
      fireEvent.click(discardBtn);
    });

    expect(mockConfirm).toHaveBeenCalled();
    expect(cleanInterruptedDownload).toHaveBeenCalledWith('qwen3.5-4b');
    expect(downloadPresetModel).not.toHaveBeenCalled();
  });

  it('does not clean interrupted download when discard button is clicked and cancelled', async () => {
    const { cleanInterruptedDownload, downloadPresetModel } = await import(
      '../../../services/tauri/app'
    );
    mockConfirm.mockResolvedValueOnce(false);

    const interruptedCard = {
      ...mockInstalledCard,
      isInstalled: false,
      installedPath: null,
      installedSizeBytes: null,
      interruptedDownload: {
        modelId: 'qwen3.5-4b',
        downloadedBytes: 1370468944,
        totalBytes: 2740937888,
        percentage: 50,
      },
    };

    vi.mocked(listLocalLlmCards).mockResolvedValueOnce({
      modelsDir: '/test/models',
      cards: [interruptedCard],
    });

    render(
      <LocalProviderAccordionItem
        config={mockConfig}
        isOpen={true}
        onToggle={vi.fn()}
        applyLlmSettings={vi.fn()}
        t={defaultT}
      />
    );

    await vi.waitFor(() => {
      expect(screen.getByText(/Paused \(50%\)/)).toBeTruthy();
    });

    const discardBtn = screen.getByRole('button', {
      name: /Discard incomplete download Qwen3.5 4B/i,
    });
    await act(async () => {
      fireEvent.click(discardBtn);
    });

    expect(mockConfirm).toHaveBeenCalled();
    expect(cleanInterruptedDownload).not.toHaveBeenCalled();
    expect(downloadPresetModel).not.toHaveBeenCalled();
  });

  it('allows parallel downloads within the same model family, immediate cancel, and deleting another installed model', async () => {
    const {
      cancelDownload: mockCancelDownload,
      deletePresetModel: mockDeletePresetModel,
      downloadPresetModel: mockDownloadPresetModel,
    } = await import('../../../services/tauri/app');

    let resolveDl4b!: (value: string) => void;
    let resolveDl9b!: (value: string) => void;
    vi.mocked(mockDownloadPresetModel)
      .mockImplementationOnce(
        () =>
          new Promise<string>((resolve) => {
            resolveDl4b = resolve;
          })
      )
      .mockImplementationOnce(
        () =>
          new Promise<string>((resolve) => {
            resolveDl9b = resolve;
          })
      );
    vi.mocked(mockCancelDownload).mockResolvedValue(true);
    vi.mocked(mockDeletePresetModel).mockResolvedValue(undefined);
    mockConfirm.mockResolvedValueOnce(true);

    const card4b = {
      ...mockInstalledCard,
      id: 'qwen3.5-4b',
      name: 'Qwen3.5 4B',
      groupId: 'qwen3.5',
      versionLabel: '4B Q4_K_M',
      isInstalled: false,
      installedPath: null,
      installedSizeBytes: null,
    };
    const card9b = {
      ...mockInstalledCard,
      id: 'qwen3.5-9b',
      name: 'Qwen3.5 9B',
      groupId: 'qwen3.5',
      versionLabel: '9B Q4_K_M',
      isInstalled: false,
      installedPath: null,
      installedSizeBytes: null,
    };
    const cardInstalled = {
      ...mockInstalledCard,
      id: 'gemma-4-e2b',
      name: 'Gemma 4 E2B',
      groupId: 'gemma-4',
      versionLabel: 'E2B',
      isInstalled: true,
      installedPath: '/test/models/gemma-4-e2b.gguf',
      installedSizeBytes: 1_000_000_000,
    };

    vi.mocked(listLocalLlmCards).mockResolvedValue({
      modelsDir: '/test/models',
      cards: [card4b, card9b, cardInstalled],
    });
    useModelDownloadStore.setState({ downloads: {}, catalogRevision: 0 });

    render(
      <LocalProviderAccordionItem
        config={mockConfig}
        isOpen={true}
        onToggle={vi.fn()}
        applyLlmSettings={vi.fn()}
        t={defaultT}
      />
    );

    const download9bBtn = await screen.findByRole('button', {
      name: /(Download|下载) Qwen3\.5 9B/i,
    });
    const download4bBtn = screen.getByRole('button', {
      name: /(Download|下载) Qwen3\.5 4B/i,
    });

    // Start first download
    await act(async () => {
      fireEvent.click(download4bBtn);
    });
    await vi.waitFor(() => {
      expect(mockDownloadPresetModel).toHaveBeenCalledWith(
        expect.objectContaining({ modelId: 'qwen3.5-4b' })
      );
    });

    // Sibling variant in the same family group must remain enabled and start in parallel
    expect((download9bBtn as HTMLButtonElement).disabled).toBe(false);
    await act(async () => {
      fireEvent.click(download9bBtn);
    });
    await vi.waitFor(() => {
      expect(mockDownloadPresetModel).toHaveBeenCalledWith(
        expect.objectContaining({ modelId: 'qwen3.5-9b' })
      );
    });

    // Both downloads show progress bars simultaneously
    expect(screen.getAllByRole('progressbar')).toHaveLength(2);

    // Deleting another installed model works while downloads are active
    const deleteInstalledBtn = screen.getByRole('button', {
      name: /(Delete|删除) Gemma 4 E2B/i,
    });
    await act(async () => {
      fireEvent.click(deleteInstalledBtn);
    });
    await vi.waitFor(() => {
      expect(mockDeletePresetModel).toHaveBeenCalledWith('gemma-4-e2b');
    });

    // Cancel first download immediately updates UI & calls backend cancel
    const cancelBtns = screen.getAllByRole('button', { name: /(Cancel|取消)/i });
    await act(async () => {
      fireEvent.click(cancelBtns[0]);
    });
    await vi.waitFor(() => {
      expect(mockCancelDownload).toHaveBeenCalled();
      expect(screen.getAllByRole('progressbar')).toHaveLength(1);
    });

    // Settle pending promises
    await act(async () => {
      resolveDl4b('/test/models/qwen3.5-4b.gguf');
      resolveDl9b('/test/models/qwen3.5-9b.gguf');
    });
  });
});
