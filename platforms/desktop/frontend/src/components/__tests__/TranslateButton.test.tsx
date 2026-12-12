import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import type * as ReactI18Next from 'react-i18next';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TranscriptSessionProvider } from '../../contexts/TranscriptSessionContext';
import type * as RecognizerModule from '../../services/tauri/recognizer';
import { translationService } from '../../services/translationService';
import { useConfigStore } from '../../stores/configStore';
import { useProjectStore } from '../../stores/projectStore';
import { useTranscriptRuntimeStore } from '../../stores/transcriptRuntimeStore';
import {
  DEFAULT_SESSION_DATA,
  useTranscriptStore as useCanonicalTranscriptStore,
} from '../../stores/transcriptStore';
import { useTranscriptStore } from '../../test-utils/transcriptStoreTestUtils';
import { DEFAULT_PROJECT_PIPELINE } from '../../types/project';
import { TranslateButton } from '../TranslateButton';

// Mock dependencies
vi.mock('react-i18next', async (importOriginal) => {
  const actual = await importOriginal<typeof ReactI18Next>();
  return {
    ...actual,
    useTranslation: () => ({
      t: (key: string) => key,
      i18n: { language: 'en' },
    }),
  };
});

// Mock useDialogStore
vi.mock('../../stores/dialogStore', () => ({
  useDialogStore: (selector: any) =>
    selector({
      showError: vi.fn(),
    }),
}));
vi.mock('../../services/translationService', () => ({
  translationService: {
    translateCurrentTranscript: vi.fn(),
  },
}));

const mockToggleLiveTranslation = vi.fn().mockResolvedValue(undefined);
vi.mock('../../services/tauri/recognizer', async (importOriginal) => {
  const actual = await importOriginal<typeof RecognizerModule>();
  return {
    ...actual,
    toggleLiveTranslation: (...args: unknown[]) => mockToggleLiveTranslation(...args),
  };
});

const mockIsModelInstalled = vi.fn().mockResolvedValue(true);
vi.mock('../../services/modelService', () => ({
  PRESET_MODELS: [],
  PRESET_MODELS_MAP: new Map(),
  modelService: {
    isModelInstalled: (...args: unknown[]) => mockIsModelInstalled(...args),
  },
}));

describe('TranslateButton', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockIsModelInstalled.mockReset().mockResolvedValue(true);
    localStorage.clear();

    useProjectStore.setState({ activeProjectId: null, projects: [] });
    useCanonicalTranscriptStore.setState((state) => ({
      sessions: {
        ...state.sessions,
        [state.activeSessionId]: {
          ...(state.sessions[state.activeSessionId] ?? DEFAULT_SESSION_DATA),
          projectId: undefined,
          pipelineSnapshot: undefined,
        },
      },
    }));
    // Reset store
    useTranscriptStore
      .getState()
      .setSegments([{ id: '1', start: 0, end: 1, text: 'Hello', isFinal: true }]);
    useTranscriptStore.setState({ llmStates: {} });

    useConfigStore.setState({
      config: {
        ...useConfigStore.getState().config,
        translationLanguage: 'zh',
        realtimeTranslationSourceLanguage: 'en',
        realtimeTranslationEnabled: false,
        llmSettings: {
          activeProvider: 'open_ai',
          providers: {
            open_ai: {
              apiHost: 'https://api.test',
              apiKey: 'test-key',
              temperature: 0.7,
            },
          },
          models: {
            'open-ai-test': {
              id: 'open-ai-test',
              provider: 'open_ai',
              model: 'test-model',
            },
          },
          modelOrder: ['open-ai-test'],
          selections: {
            translationModelId: 'open-ai-test',
          },
        },
      } as any,
    });

    useTranscriptStore.setState({
      config: useConfigStore.getState().config as any,
    });
  });
  afterEach(() => {
    useTranscriptRuntimeStore.setState({ isRecording: false });
    useTranscriptStore.setState({ recordingSessionId: null });
  });

  it('renders the translate button', () => {
    render(<TranslateButton />);
    const button = screen.getByRole('button', { expanded: false });
    expect(button).toBeDefined();
  });

  it('shows dropdown options when clicked', () => {
    render(<TranslateButton />);
    const button = screen.getByRole('button', { expanded: false });
    fireEvent.click(button);

    screen.getByText('translation.start');
    screen.getByText('translation.hide_bilingual');
    screen.getByPlaceholderText('translation.search_placeholder');
    screen.getByText('translation.commonly_used');
    screen.getByText('translation.all_languages');
  });

  it('toggles bilingual translation visibility when toggle button is clicked', () => {
    render(<TranslateButton />);
    const button = screen.getByRole('button', { expanded: false });
    fireEvent.click(button);

    const toggleBtn = screen.getByText('translation.hide_bilingual');
    fireEvent.click(toggleBtn);

    expect(useTranscriptStore.getState().getLlmState('current').isTranslationVisible).toBe(false);

    // Reopen menu
    fireEvent.click(button);
    const showBtn = screen.getByText('translation.show_bilingual');
    fireEvent.click(showBtn);

    expect(useTranscriptStore.getState().getLlmState('current').isTranslationVisible).toBe(true);
  });

  it('filters languages by search query', () => {
    render(<TranslateButton />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));

    const searchInput = screen.getByPlaceholderText('translation.search_placeholder');

    // Let's filter to Spanish
    fireEvent.change(searchInput, { target: { value: 'spanish' } });

    screen.getByText('translation.search_results');
    expect(screen.queryByText('translation.commonly_used')).toBeNull();
    screen.getByText('Spanish');
  });

  it('uses the same search and keyboard controls for both fields and restores focus', () => {
    render(<TranslateButton />);
    const trigger = screen.getByRole('button', { name: 'translation.translate_all' });
    fireEvent.click(trigger);
    expect(screen.queryByRole('button', { name: 'English', pressed: false })).toBeNull();
    expect(
      screen.queryByRole('button', { name: 'translation.auto_detect', pressed: false })
    ).toBeNull();

    const source = screen.getByRole('button', { name: /translation.source_language/ });
    fireEvent.click(source);
    const search = screen.getByRole('textbox', { name: 'translation.search_placeholder' });
    expect(document.activeElement).toBe(search);
    expect(
      screen.getByRole('button', { name: 'translation.auto_detect', pressed: false })
    ).toBeDefined();
    fireEvent.change(search, { target: { value: 'spanish' } });
    fireEvent.keyDown(search, { key: 'ArrowDown' });
    const spanish = screen.getByRole('button', { name: 'Spanish', pressed: false });
    expect(document.activeElement).toBe(spanish);
    fireEvent.click(spanish);
    expect(document.activeElement).toBe(source);
    expect(source.getAttribute('aria-expanded')).toBe('false');
    expect(useConfigStore.getState().config.realtimeTranslationSourceLanguage).toBe('es');

    const target = screen.getByRole('button', { name: /translation.target_language/ });
    fireEvent.click(target);
    expect(screen.queryByRole('button', { name: 'Spanish', pressed: false })).toBeNull();
    const targetSearch = screen.getByRole('textbox', { name: 'translation.search_placeholder' });
    expect(document.activeElement).toBe(targetSearch);
    expect((targetSearch as HTMLInputElement).value).toBe('');
    fireEvent.keyDown(targetSearch, { key: 'Escape' });
    expect(document.activeElement).toBe(target);
    fireEvent.keyDown(target, { key: 'Escape' });
    expect(document.activeElement).toBe(trigger);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('selects auto detection from the shared source-language picker', () => {
    render(<TranslateButton />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));
    fireEvent.click(screen.getByRole('button', { name: /translation.source_language/ }));
    fireEvent.click(screen.getByRole('button', { name: 'translation.auto_detect' }));

    expect(useConfigStore.getState().config.realtimeTranslationSourceLanguage).toBe('auto');
    expect(useConfigStore.getState().config.realtimeTranslationTargetLanguage).toBe('zh');
  });

  it('stores the selected target in a session pipeline snapshot', () => {
    render(<TranslateButton />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));
    fireEvent.click(screen.getByText('Spanish'));

    const session = useCanonicalTranscriptStore.getState().sessions.default;
    expect(session.pipelineSnapshot?.targetLanguage).toBe('es');
  });

  it('displays no results when search query has no match', () => {
    render(<TranslateButton />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));

    const searchInput = screen.getByPlaceholderText('translation.search_placeholder');
    fireEvent.change(searchInput, { target: { value: 'nonexistentlanguagequery' } });

    screen.getByText('translation.no_results');
  });

  it('persists selected language to recent languages on selection', async () => {
    const { unmount } = render(<TranslateButton />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));

    // Find Afrikaans in all languages list and click it
    const afrikaansBtn = screen.getByRole('button', { name: 'Afrikaans', pressed: false });
    fireEvent.click(afrikaansBtn);

    // Wait for state updates
    expect(useConfigStore.getState().config.translationLanguage).toBe('af');

    // Unmount first instance to prevent duplicate elements in JSDOM
    unmount();

    // Re-open menu to verify it is stored in recent languages
    render(<TranslateButton />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));

    const storedRecents = localStorage.getItem('sona_recent_translation_languages');
    expect(storedRecents).toContain('af');
  });

  it('updates project pipeline target language when in project with pipeline enabled', async () => {
    const mockUpdateProjectPipeline = vi.fn().mockResolvedValue(undefined);
    useProjectStore.setState({
      activeProjectId: 'proj-1',
      projects: [
        {
          id: 'proj-1',
          name: 'Project 1',
          createdAt: 1000,
          updatedAt: 1000,
          pipeline: {
            ...DEFAULT_PROJECT_PIPELINE,
            enabled: true,
            autoPolish: false,
            autoTranslate: true,
            targetLanguage: 'zh',
          },
        },
      ],
      updateProjectPipeline: mockUpdateProjectPipeline,
    });

    render(<TranslateButton />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));

    const afrikaansBtn = screen.getByText('Afrikaans');
    fireEvent.click(afrikaansBtn);

    await waitFor(() => {
      expect(mockUpdateProjectPipeline).toHaveBeenCalledWith(
        'proj-1',
        expect.objectContaining({
          targetLanguage: 'af',
        })
      );
      expect(useConfigStore.getState().config.translationLanguage).toBe('af');
    });
  });

  it('passes effectiveTargetLang to translateCurrentTranscript when translation starts', async () => {
    useProjectStore.setState({
      activeProjectId: 'proj-1',
      projects: [
        {
          id: 'proj-1',
          name: 'Project 1',
          createdAt: 1000,
          updatedAt: 1000,
          pipeline: {
            ...DEFAULT_PROJECT_PIPELINE,
            enabled: true,
            autoPolish: false,
            autoTranslate: true,
            targetLanguage: 'es',
          },
        },
      ],
    });

    render(<TranslateButton />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));

    const startBtn = screen.getByText('translation.start');
    fireEvent.click(startBtn);

    expect(translationService.translateCurrentTranscript).toHaveBeenCalledWith('es', {
      sessionId: 'default',
      sourceLanguage: 'en',
    });
  });

  it('renders A => B language selector and swaps languages when clicking swap button', () => {
    render(<TranslateButton />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));

    const swapBtn = screen.getByRole('button', { name: 'translation.swap_languages' });
    expect(swapBtn).toBeDefined();

    fireEvent.click(swapBtn);
    const config = useConfigStore.getState().config;
    expect(config.realtimeTranslationSourceLanguage).toBe('zh');
    expect(config.realtimeTranslationTargetLanguage).toBe('en');
  });

  it('renders realtime translation toggle card during active recording and calls toggleLiveTranslation', async () => {
    useTranscriptRuntimeStore.setState({ isRecording: true });
    render(<TranslateButton />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));

    screen.getByText('translation.realtime_toggle');
    screen.getByText('translation.realtime_toggle_desc');
    expect(screen.queryByText('translation.start')).toBeNull();

    const toggleSwitch = screen.getByRole('switch');
    fireEvent.click(toggleSwitch);

    await waitFor(() => {
      expect(mockToggleLiveTranslation).toHaveBeenCalledWith(
        expect.objectContaining({
          enabled: true,
        })
      );
    });

    useTranscriptRuntimeStore.setState({ isRecording: false });
  });

  it('displays download badge for uninstalled local ONNX models', async () => {
    mockIsModelInstalled.mockImplementation(async (id: unknown) => id === 'opus-mt-zh-en');
    useConfigStore.setState({
      config: {
        ...useConfigStore.getState().config,
        realtimeTranslationEngine: 'onnx',
        realtimeTranslationSourceLanguage: 'zh',
        translationLanguage: 'ja',
        llmSettings: {
          activeProvider: 'local',
          providers: {},
          models: {
            local_nmt: {
              id: 'local_nmt',
              provider: 'local',
              model: 'opus-mt-zh-en',
            },
          },
          modelOrder: ['local_nmt'],
          selections: {
            translationModelId: 'local_nmt',
          },
        },
      },
    });
    useTranscriptStore.setState({
      config: useConfigStore.getState().config,
    });

    render(<TranslateButton />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));

    await waitFor(() => {
      expect(screen.getByText('translation.not_downloaded').closest('button')?.disabled).toBe(true);
      expect(
        (screen.getByRole('button', { name: 'English', pressed: false }) as HTMLButtonElement)
          .disabled
      ).toBe(false);
      expect(screen.queryByRole('button', { name: 'French', pressed: false })).toBeNull();
    });
  });

  it('focuses first language candidate when pressing ArrowDown in search input', () => {
    render(<TranslateButton />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));

    const searchInput = screen.getByPlaceholderText('translation.search_placeholder');
    fireEvent.keyDown(searchInput, { key: 'ArrowDown' });

    const firstCandidate = screen.getByRole('button', {
      name: 'Chinese (Simplified)',
      pressed: true,
    });
    expect(document.activeElement).toBe(firstCandidate);
  });

  it('displays download badge for uninstalled local ONNX model when sourceLanguage is auto and target is en', async () => {
    mockIsModelInstalled.mockImplementation(async (id: unknown) => id === 'opus-mt-en-zh');
    useConfigStore.setState({
      config: {
        ...useConfigStore.getState().config,
        realtimeTranslationEngine: 'onnx',
        realtimeTranslationSourceLanguage: 'auto',
        translationLanguage: 'en',
        llmSettings: {
          activeProvider: 'local',
          providers: {},
          models: {
            local_nmt: {
              id: 'local_nmt',
              provider: 'local',
              model: 'opus-mt-en-zh',
            },
          },
          modelOrder: ['local_nmt'],
          selections: {
            translationModelId: 'local_nmt',
          },
        },
      },
    });
    useTranscriptStore.setState({
      config: useConfigStore.getState().config,
    });

    render(<TranslateButton />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));

    await waitFor(() => {
      expect(screen.getAllByText('translation.not_downloaded').length).toBeGreaterThan(0);
    });
  });

  it('keeps target as zh when swapping languages in local ONNX mode with Japanese', async () => {
    useConfigStore.setState({
      config: {
        ...useConfigStore.getState().config,
        realtimeTranslationEngine: 'onnx',
        realtimeTranslationSourceLanguage: 'zh',
        translationLanguage: 'ja',
        llmSettings: {
          activeProvider: 'local',
          providers: {},
          models: {
            local_nmt: {
              id: 'local_nmt',
              provider: 'local',
              model: 'opus-mt-zh-ja',
            },
          },
          modelOrder: ['local_nmt'],
          selections: {
            translationModelId: 'local_nmt',
          },
        },
      },
    });
    useTranscriptStore.setState({
      config: useConfigStore.getState().config,
    });

    render(<TranslateButton />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));

    await waitFor(() =>
      expect(
        (screen.getByRole('button', { name: 'translation.swap_languages' }) as HTMLButtonElement)
          .disabled
      ).toBe(false)
    );
    fireEvent.click(screen.getByRole('button', { name: 'translation.swap_languages' }));

    const updatedConfig = useConfigStore.getState().config;
    expect(updatedConfig.realtimeTranslationSourceLanguage).toBe('ja');
    expect(updatedConfig.realtimeTranslationTargetLanguage).toBe('zh');
    expect(updatedConfig.translationLanguage).toBe('zh');
  });

  it('rolls back realtimeTranslationEnabled when toggleLiveTranslation throws error', async () => {
    useTranscriptRuntimeStore.setState({ isRecording: true });
    useConfigStore.setState({
      config: {
        ...useConfigStore.getState().config,
        realtimeTranslationEnabled: false,
      },
    });

    mockToggleLiveTranslation.mockRejectedValueOnce(new Error('Network error'));

    render(<TranslateButton />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));

    const toggleSwitch = screen.getByRole('switch');
    fireEvent.click(toggleSwitch);

    await waitFor(() => {
      expect(mockToggleLiveTranslation).toHaveBeenCalled();
    });

    await waitFor(() => {
      expect(useConfigStore.getState().config.realtimeTranslationEnabled).toBe(false);
    });
  });

  it('renders batch Start Translation button when viewing historical transcript during active recording', () => {
    useTranscriptRuntimeStore.setState({ isRecording: true });
    useTranscriptStore.setState({
      recordingSessionId: 'live-session-123',
      sourceHistoryId: 'historical-session-456',
    });

    render(<TranslateButton />);
    const button = screen.getByRole('button', { expanded: false });
    fireEvent.click(button);

    // Should NOT render real-time toggle
    expect(screen.queryByRole('switch')).toBeNull();
    // Should render the batch translation button
    expect(screen.getByText('translation.start')).toBeDefined();
  });

  it('disables language changes while an active batch is post-processing', async () => {
    const { useBatchQueueStore } = await import('../../stores/batchQueueStore');
    const sessionId = useCanonicalTranscriptStore.getState().activeSessionId;
    useBatchQueueStore.setState({
      queueItems: [
        {
          id: sessionId,
          filename: 'audio.wav',
          filePath: '/audio.wav',
          status: 'processing',
          progress: 95,
          lastKnownStage: 'translating',
          segments: [],
          projectId: null,
          pipelineSnapshot: {
            ...DEFAULT_PROJECT_PIPELINE,
            isProjectPipeline: false,
            targetLanguage: 'zh',
          },
        },
      ],
      activeItemId: sessionId,
    });

    render(<TranslateButton />);
    fireEvent.click(screen.getByRole('button', { expanded: false }));

    await waitFor(() => {
      expect(
        (screen.getByRole('button', { name: /translation.source_language/ }) as HTMLButtonElement)
          .disabled
      ).toBe(true);
      expect(
        (screen.getByRole('button', { name: /translation.target_language/ }) as HTMLButtonElement)
          .disabled
      ).toBe(true);
      expect(screen.queryByPlaceholderText('translation.search_placeholder')).toBeNull();
    });
    useBatchQueueStore.setState({ queueItems: [], activeItemId: null });
  });

  it('uses recording session project and frozen pipelineSnapshot when activeProjectId switches mid-recording', async () => {
    useConfigStore.setState({
      config: {
        ...useConfigStore.getState().config,
        realtimeTranslationEngine: 'llm',
        realtimeTranslationSourceLanguage: 'auto',
        translationLanguage: 'zh',
      },
    });
    const updateProjectPipelineSpy = vi.fn().mockResolvedValue(undefined);
    useProjectStore.setState({
      activeProjectId: 'proj-b',
      updateProjectPipeline: updateProjectPipelineSpy,
      projects: [
        {
          id: 'proj-a',
          name: 'Project A',
          createdAt: 1,
          updatedAt: 1,
          pipeline: {
            ...DEFAULT_PROJECT_PIPELINE,
            enabled: true,
            autoTranslate: true,
            targetLanguage: 'ja',
          },
        },
        {
          id: 'proj-b',
          name: 'Project B',
          createdAt: 2,
          updatedAt: 2,
          pipeline: {
            ...DEFAULT_PROJECT_PIPELINE,
            enabled: true,
            autoTranslate: true,
            targetLanguage: 'fr',
          },
        },
      ],
    });
    useTranscriptRuntimeStore.setState({ isRecording: true });
    useCanonicalTranscriptStore.setState({
      activeSessionId: 'rec-a',
      recordingSessionId: 'rec-a',
      sessions: {
        ...useCanonicalTranscriptStore.getState().sessions,
        'rec-a': {
          ...DEFAULT_SESSION_DATA,
          projectId: 'proj-a',
          pipelineSnapshot: {
            ...DEFAULT_PROJECT_PIPELINE,
            enabled: true,
            autoTranslate: true,
            targetLanguage: 'ja',
            isProjectPipeline: true,
          },
          segments: [{ id: '1', start: 0, end: 1, text: 'Hello', isFinal: true }],
        },
      },
    });

    render(
      <TranscriptSessionProvider sessionId="rec-a" isActive={true}>
        <TranslateButton />
      </TranscriptSessionProvider>
    );

    fireEvent.click(screen.getByRole('button', { expanded: false }));
    expect(screen.getByRole('button', { name: 'Japanese', pressed: true })).toBeDefined();
    expect(screen.getByRole('button', { name: 'French', pressed: false })).toBeDefined();

    fireEvent.click(screen.getByText('Afrikaans'));

    await waitFor(() => {
      expect(updateProjectPipelineSpy).toHaveBeenCalledWith(
        'proj-a',
        expect.objectContaining({ targetLanguage: 'af' })
      );
      expect(
        useCanonicalTranscriptStore.getState().sessions['rec-a']?.pipelineSnapshot?.targetLanguage
      ).toBe('af');
    });
    expect(useProjectStore.getState().activeProjectId).toBe('proj-b');
  });
});
