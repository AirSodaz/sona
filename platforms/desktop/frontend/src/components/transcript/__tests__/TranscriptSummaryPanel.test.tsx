import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  addLlmModel,
  createLlmSettings,
  setFeatureModelSelection,
  updateProviderSetting,
} from '../../../services/llm/state';
import { DEFAULT_CONFIG } from '../../../stores/configStore';
import { useDialogStore } from '../../../stores/dialogStore';
import { useTranscriptStore } from '../../../test-utils/transcriptStoreTestUtils';
import { TranscriptSummaryPanel } from '../TranscriptSummaryPanel';

const mockLoadSummary = vi.fn();
const mockSetActiveTemplate = vi.fn();
const mockGenerateSummary = vi.fn();
const mockUpdateSummaryRecord = vi.fn();
const mockOnClose = vi.fn();

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) => {
      if (key === 'summary.empty_state' && options?.template) {
        return `summary.empty_state:${options.template}`;
      }
      if (key === 'summary.generating_progress' && options?.progress !== undefined) {
        return `summary.generating_progress:${options.progress}`;
      }
      return key;
    },
  }),
  initReactI18next: {
    type: '3rdParty',
    init: () => undefined,
  },
}));

vi.mock('../../../services/summaryService', async () => {
  const actual = await vi.importActual<typeof import('../../../services/summaryService')>(
    '../../../services/summaryService'
  );
  return {
    ...actual,
    summaryService: {
      loadSummary: (...args: unknown[]) => mockLoadSummary(...args),
      setActiveTemplate: (...args: unknown[]) => mockSetActiveTemplate(...args),
      generateSummary: (...args: unknown[]) => mockGenerateSummary(...args),
      updateSummaryRecord: (...args: unknown[]) => mockUpdateSummaryRecord(...args),
    },
  };
});

function createSummaryReadyConfig() {
  let llmSettings = createLlmSettings('open_ai');
  llmSettings = updateProviderSetting(llmSettings, 'open_ai', {
    apiHost: 'https://api.openai.com',
    apiKey: 'test-key',
  });
  llmSettings = addLlmModel(llmSettings, { provider: 'open_ai', model: 'gpt-4o-mini' });
  llmSettings = setFeatureModelSelection(llmSettings, 'summary', llmSettings.modelOrder[0]);

  return {
    ...DEFAULT_CONFIG,
    llmSettings,
  };
}

describe('TranscriptSummaryPanel', () => {
  beforeEach(() => {
    localStorage.clear();
    vi.clearAllMocks();
    mockLoadSummary.mockResolvedValue(undefined);
    mockSetActiveTemplate.mockResolvedValue(undefined);
    mockGenerateSummary.mockResolvedValue(undefined);
    mockUpdateSummaryRecord.mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      value: {
        writeText: vi.fn().mockResolvedValue(undefined),
      },
      configurable: true,
    });

    useTranscriptStore.setState({
      segments: [],
      sourceHistoryId: null,
      summaryStates: {},
      config: createSummaryReadyConfig(),
    });
  });

  it('renders nothing when isOpen is false', () => {
    render(<TranscriptSummaryPanel isOpen={false} onClose={mockOnClose} />);
    expect(screen.queryByText('summary.title')).toBeNull();
  });

  it('renders Markdown preview by default without stale status, and supports template switching, generating, and copying', async () => {
    useTranscriptStore.setState({
      sourceHistoryId: 'history-1',
      segments: [{ id: '1', text: 'Modified transcript text', start: 0, end: 1, isFinal: true }],
      summaryStates: {
        'history-1': {
          activeTemplateId: 'general',
          record: {
            templateId: 'general',
            content: '## History summary\n\n- **Key point**',
            generatedAt: '2026-04-22T10:00:00.000Z',
            sourceFingerprint: '1:Old transcript text:0:1:true',
          },
          streamingContent: undefined,
          isGenerating: false,
          generationProgress: 0,
        },
      },
    });

    render(<TranscriptSummaryPanel isOpen={true} onClose={mockOnClose} />);

    await waitFor(() => {
      expect(mockLoadSummary).toHaveBeenCalledWith('history-1');
    });

    screen.getByText('summary.title');
    expect(screen.queryByText('summary.stale')).toBeNull();
    expect(screen.queryByRole('textbox')).toBeNull();
    expect(document.querySelector('.summary-markdown-content h5')?.textContent).toBe(
      'History summary'
    );
    expect(document.querySelector('.summary-markdown-content strong')?.textContent).toBe(
      'Key point'
    );

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'summary.templates.general' }));
    });
    await waitFor(() => {
      screen.getByRole('option', { name: 'summary.templates.meeting' });
    });
    await act(async () => {
      fireEvent.click(screen.getByRole('option', { name: 'summary.templates.meeting' }));
    });
    expect(mockSetActiveTemplate).toHaveBeenCalledWith('meeting', {
      sessionId: 'default',
      historyId: 'history-1',
    });

    await act(async () => {
      fireEvent.click(screen.getByText('summary.regenerate'));
    });
    expect(mockGenerateSummary).toHaveBeenCalledWith({
      templateId: 'general',
      sessionId: 'default',
    });

    await act(async () => {
      fireEvent.click(screen.getByText('summary.copy'));
    });

    expect(navigator.clipboard.writeText).toHaveBeenCalledWith(
      '## History summary\n\n- **Key point**'
    );
    await waitFor(() => {
      screen.getByText('summary.copied');
    });

    await act(async () => {
      fireEvent.click(screen.getByLabelText('common.close'));
    });
    expect(mockOnClose).toHaveBeenCalled();
  });

  it('toggles into edit mode and auto-saves draft edits on blur, done, before template switches, before regenerate, and before close', async () => {
    useTranscriptStore.setState({
      sourceHistoryId: 'history-1',
      segments: [{ id: '1', text: 'Transcript text', start: 0, end: 1, isFinal: true }],
      summaryStates: {
        'history-1': {
          activeTemplateId: 'general',
          record: {
            templateId: 'general',
            content: 'History summary',
            generatedAt: '2026-04-22T10:00:00.000Z',
            sourceFingerprint: '1:Transcript text:0:1:true',
          },
          streamingContent: undefined,
          isGenerating: false,
          generationProgress: 0,
        },
      },
    });

    render(<TranscriptSummaryPanel isOpen={true} onClose={mockOnClose} />);

    // Enter edit mode via the Edit toggle button
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'summary.edit' }));
    });

    const textarea = screen.getByRole('textbox');

    await act(async () => {
      fireEvent.change(textarea, { target: { value: 'Blur draft' } });
      fireEvent.blur(textarea);
    });
    await waitFor(() => {
      expect(mockUpdateSummaryRecord).toHaveBeenCalledWith('Blur draft', {
        sessionId: 'default',
        historyId: 'history-1',
      });
    });

    // Save via Done button and exit back to Markdown preview
    await act(async () => {
      fireEvent.change(screen.getByRole('textbox'), { target: { value: 'Done draft' } });
      fireEvent.click(screen.getByRole('button', { name: 'summary.done' }));
    });
    await waitFor(() => {
      expect(mockUpdateSummaryRecord).toHaveBeenCalledWith('Done draft', {
        sessionId: 'default',
        historyId: 'history-1',
      });
      expect(screen.queryByRole('textbox')).toBeNull();
    });

    // Re-enter edit mode for template switch & regenerate tests
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'summary.edit' }));
    });

    await act(async () => {
      fireEvent.change(screen.getByRole('textbox'), { target: { value: 'Template draft' } });
      fireEvent.click(screen.getByRole('button', { name: 'summary.templates.general' }));
    });
    await waitFor(() => {
      screen.getByRole('option', { name: 'summary.templates.meeting' });
    });
    await act(async () => {
      fireEvent.click(screen.getByRole('option', { name: 'summary.templates.meeting' }));
    });
    await waitFor(() => {
      expect(mockUpdateSummaryRecord).toHaveBeenCalledWith('Template draft', {
        sessionId: 'default',
        historyId: 'history-1',
      });
      expect(mockSetActiveTemplate).toHaveBeenCalledWith('meeting', {
        sessionId: 'default',
        historyId: 'history-1',
      });
    });

    await act(async () => {
      fireEvent.change(screen.getByRole('textbox'), { target: { value: 'Generate draft' } });
      fireEvent.click(screen.getByText('summary.regenerate'));
    });
    await waitFor(() => {
      expect(mockUpdateSummaryRecord).toHaveBeenCalledWith('Generate draft', {
        sessionId: 'default',
        historyId: 'history-1',
      });
      expect(mockGenerateSummary).toHaveBeenCalledWith({
        templateId: 'general',
        sessionId: 'default',
      });
    });

    // Re-enter edit mode to verify save-on-close
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'summary.edit' }));
    });
    await act(async () => {
      fireEvent.change(screen.getByRole('textbox'), { target: { value: 'Close draft' } });
      fireEvent.click(screen.getByLabelText('common.close'));
    });
    await waitFor(() => {
      expect(mockUpdateSummaryRecord).toHaveBeenCalledWith('Close draft', {
        sessionId: 'default',
        historyId: 'history-1',
      });
      expect(mockOnClose).toHaveBeenCalled();
    });
  });

  it('handles updateSummaryRecord failure without trapping the user on close', async () => {
    const showErrorSpy = vi.spyOn(useDialogStore.getState(), 'showError').mockResolvedValue();
    mockUpdateSummaryRecord.mockRejectedValueOnce(new Error('disk full'));
    useTranscriptStore.setState({
      sourceHistoryId: 'history-1',
      segments: [{ id: '1', text: 'Transcript text', start: 0, end: 1, isFinal: true }],
      summaryStates: {
        'history-1': {
          activeTemplateId: 'general',
          record: {
            templateId: 'general',
            content: 'Original summary',
            generatedAt: '2026-04-22T10:00:00.000Z',
            sourceFingerprint: '1:Transcript text:0:1:true',
          },
          streamingContent: undefined,
          isGenerating: false,
          generationProgress: 0,
        },
      },
    });

    render(<TranscriptSummaryPanel isOpen={true} onClose={mockOnClose} />);

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'summary.edit' }));
    });
    await act(async () => {
      fireEvent.change(screen.getByRole('textbox'), { target: { value: 'Unsaved edit' } });
      fireEvent.click(screen.getByLabelText('common.close'));
    });

    await waitFor(() => {
      expect(showErrorSpy).toHaveBeenCalledWith(
        expect.objectContaining({ code: 'summary.save_failed' })
      );
      expect(mockOnClose).toHaveBeenCalled();
    });
    showErrorSpy.mockRestore();
  });

  it('shows generating status, renders streamed Markdown live, and disables editing while generating', async () => {
    useTranscriptStore.setState({
      segments: [{ id: '1', text: 'Transcript text', start: 0, end: 1, isFinal: true }],
      summaryStates: {
        'session:default': {
          activeTemplateId: 'general',
          record: undefined,
          streamingContent: '### Streaming summary text',
          isGenerating: true,
          generationProgress: 42,
        },
      },
    });

    await act(async () => {
      render(<TranscriptSummaryPanel isOpen={true} onClose={mockOnClose} />);
      await Promise.resolve();
    });

    screen.getByText('summary.generating_progress:42');
    screen.getByText('summary.generating_short');
    expect(
      (screen.getByRole('button', { name: 'summary.generating_short' }) as HTMLButtonElement)
        .disabled
    ).toBe(true);
    expect(
      (screen.getByRole('button', { name: 'summary.edit' }) as HTMLButtonElement).disabled
    ).toBe(true);
    await waitFor(() => {
      screen.getByText('Streaming summary text');
    });
  });

  it('shows empty state with a Write Summary button when no record exists, and enters edit mode on click', async () => {
    useTranscriptStore.setState({
      segments: [{ id: '1', text: 'Transcript text', start: 0, end: 1, isFinal: true }],
      summaryStates: {
        'session:default': {
          activeTemplateId: 'general',
          record: undefined,
          streamingContent: undefined,
          isGenerating: false,
          generationProgress: 0,
        },
      },
    });

    render(<TranscriptSummaryPanel isOpen={true} onClose={mockOnClose} />);

    expect(screen.queryByRole('textbox')).toBeNull();
    const startBtn = screen.getByRole('button', { name: 'summary.start_writing' });
    await act(async () => {
      fireEvent.click(startBtn);
    });
    screen.getByRole('textbox');
  });

  it('keeps unsaved streamed content visible in Markdown preview after generation stops', async () => {
    useTranscriptStore.setState({
      segments: [{ id: '1', text: 'Transcript text', start: 0, end: 1, isFinal: true }],
      summaryStates: {
        'session:default': {
          activeTemplateId: 'general',
          record: undefined,
          streamingContent: 'Recoverable streamed summary',
          isGenerating: false,
          generationProgress: 0,
        },
      },
    });

    await act(async () => {
      render(<TranscriptSummaryPanel isOpen={true} onClose={mockOnClose} />);
      await Promise.resolve();
    });

    await waitFor(() => {
      screen.getByText('Recoverable streamed summary');
    });
  });

  it('keeps the panel open for manual editing when summary generation is unavailable', async () => {
    const readyConfig = createSummaryReadyConfig();
    useTranscriptStore.setState({
      segments: [{ id: '1', text: 'Transcript text', start: 0, end: 1, isFinal: true }],
      config: {
        ...readyConfig,
        llmSettings: updateProviderSetting(readyConfig.llmSettings, 'open_ai', {
          apiHost: 'https://api.openai.com',
          apiKey: '',
        }),
      },
    });

    render(<TranscriptSummaryPanel isOpen={true} onClose={mockOnClose} />);

    screen.getByText('summary.manual_only_hint');
    expect(
      (screen.getByRole('button', { name: 'summary.generate' }) as HTMLButtonElement).disabled
    ).toBe(true);
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'summary.start_writing' }));
    });
    screen.getByRole('textbox');
  });

  it('allows dismissing the manual-only hint', async () => {
    const readyConfig = createSummaryReadyConfig();
    useTranscriptStore.setState({
      segments: [{ id: '1', text: 'Transcript text', start: 0, end: 1, isFinal: true }],
      config: {
        ...readyConfig,
        llmSettings: updateProviderSetting(readyConfig.llmSettings, 'open_ai', {
          apiHost: 'https://api.openai.com',
          apiKey: '',
        }),
      },
    });

    render(<TranscriptSummaryPanel isOpen={true} onClose={mockOnClose} />);

    expect(screen.getByText('summary.manual_only_hint')).toBeDefined();
    const dismissBtn = screen.getByRole('button', { name: 'common.dismiss' });
    await act(async () => {
      fireEvent.click(dismissBtn);
    });

    expect(screen.queryByText('summary.manual_only_hint')).toBeNull();
    expect(localStorage.getItem('sona_summary_manual_hint_dismissed')).toBe('true');
  });
});
