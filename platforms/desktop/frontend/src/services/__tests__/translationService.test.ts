import { invoke } from '@tauri-apps/api/core';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useProjectStore } from '../../stores/projectStore';
import { useTranscriptRuntimeStore } from '../../stores/transcriptRuntimeStore';
import {
  DEFAULT_SESSION_DATA,
  useTranscriptStore as useCanonicalTranscriptStore,
} from '../../stores/transcriptStore';
import {
  buildTestConfig as buildBaseTestConfig,
  type DeepPartial,
} from '../../test-utils/configTestUtils';
import {
  resetTranscriptStores,
  useTranscriptStore,
} from '../../test-utils/transcriptStoreTestUtils';
import type { AppConfig } from '../../types/config';
import { historyService } from '../historyService';
import type { TranscriptLlmJobResult } from '../llmTaskTypes';
import { translationService } from '../translationService';

const mockListenToLlmTaskChunks = vi.fn();
const mockListenToLlmTaskProgress = vi.fn();
const mockListenToTranscriptLlmJobUpdates = vi.fn();
const mockCreateLlmTaskId = vi.fn();
const mockCreateSnapshot = vi.fn();

const TEST_LLM_SETTINGS = {
  activeProvider: 'open_ai',
  providers: {
    open_ai: {
      apiHost: 'test-url',
      apiKey: 'test-key',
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
} satisfies NonNullable<AppConfig['llmSettings']>;

type TestConfigOverrides = DeepPartial<AppConfig>;

function buildTranslationTestConfig(overrides: TestConfigOverrides = {}): AppConfig {
  const baseLlmSettings = buildBaseTestConfig({
    llmSettings: TEST_LLM_SETTINGS,
  }).llmSettings!;
  const overrideLlmSettings = overrides.llmSettings;

  return buildBaseTestConfig({
    ...overrides,
    llmSettings: {
      ...baseLlmSettings,
      ...overrideLlmSettings,
      providers: {
        ...baseLlmSettings.providers,
        ...overrideLlmSettings?.providers,
      },
      models: {
        ...baseLlmSettings.models,
        ...overrideLlmSettings?.models,
      },
      modelOrder: overrideLlmSettings?.modelOrder ?? baseLlmSettings.modelOrder,
      selections: {
        ...baseLlmSettings.selections,
        ...overrideLlmSettings?.selections,
      },
    },
  });
}

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

vi.mock('../llmTaskTypes', () => ({
  createLlmTaskId: (...args: unknown[]) => mockCreateLlmTaskId(...args),
}));

vi.mock('../llmTaskEvents', () => ({
  listenToLlmTaskChunks: (...args: unknown[]) => mockListenToLlmTaskChunks(...args),
  listenToLlmTaskProgress: (...args: unknown[]) => mockListenToLlmTaskProgress(...args),
  listenToTranscriptLlmJobUpdates: (...args: unknown[]) =>
    mockListenToTranscriptLlmJobUpdates(...args),
}));

vi.mock('../transcriptSnapshotService', () => ({
  transcriptSnapshotService: {
    createSnapshot: (...args: unknown[]) => mockCreateSnapshot(...args),
  },
}));

vi.mock('../historyService', () => ({
  historyService: {
    createTranscriptSnapshot: vi.fn(),
    loadTranscript: vi.fn(),
    updateTranscript: vi.fn(),
  },
}));

describe('TranslationService', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    resetTranscriptStores();
    mockCreateLlmTaskId.mockReturnValue('translate-task-id');
    mockListenToLlmTaskChunks.mockResolvedValue(vi.fn());
    mockListenToLlmTaskProgress.mockResolvedValue(vi.fn());
    mockListenToTranscriptLlmJobUpdates.mockResolvedValue(vi.fn());
    mockCreateSnapshot.mockResolvedValue(null);
  });
  afterEach(() => {
    useTranscriptRuntimeStore.setState({ isRecording: false });
  });

  it('translates the active transcript incrementally and toggles visibility when finished', async () => {
    useTranscriptStore.setState({
      config: buildTranslationTestConfig({
        translationLanguage: 'ja',
      }),
      segments: [{ id: '1', start: 0, end: 1, text: 'hello', isFinal: true }],
      sourceHistoryId: null,
    });
    mockListenToLlmTaskProgress.mockImplementation(async (_taskId, _taskType, onProgress) => {
      onProgress({
        taskId: 'translate-task-id',
        taskType: 'translate',
        completedChunks: 1,
        totalChunks: 2,
      });
      expect(useTranscriptStore.getState().getLlmState('current').translationProgress).toBe(50);
      return vi.fn();
    });
    mockListenToTranscriptLlmJobUpdates.mockImplementation(async (_taskId, _taskType, onUpdate) => {
      await onUpdate({
        taskId: 'translate-task-id',
        taskType: 'translate',
        jobHistoryId: null,
        segments: [
          { id: '1', start: 0, end: 1, text: 'hello', isFinal: true, translation: 'こんにちは' },
        ],
      });
      expect(useTranscriptStore.getState().segments[0]?.translation).toBe('こんにちは');
      return vi.fn();
    });
    (invoke as unknown as ReturnType<typeof vi.fn>).mockResolvedValue({
      taskId: 'translate-task-id',
      taskType: 'translate',
      jobHistoryId: null,
      segments: [
        { id: '1', start: 0, end: 1, text: 'hello', isFinal: true, translation: 'こんにちは' },
      ],
    });

    await translationService.translateCurrentTranscript();

    expect(invoke).toHaveBeenCalledWith('run_transcript_llm_job', {
      request: expect.objectContaining({
        taskId: 'translate-task-id',
        taskType: 'translate',
        jobHistoryId: null,
        config: expect.objectContaining({ apiKey: 'test-key', temperature: 0.7 }),
        segments: [{ id: '1', start: 0, end: 1, text: 'hello', isFinal: true }],
        targetLanguage: 'ja',
        targetLanguageName: 'Japanese',
      }),
    });
    expect(useTranscriptStore.getState().segments[0]?.translation).toBe('こんにちは');
    expect(useTranscriptStore.getState().getLlmState('current')).toEqual(
      expect.objectContaining({
        isTranslating: false,
        translationProgress: 100,
        isTranslationVisible: true,
      })
    );
  });

  it('falls back to final result when no chunk event arrives', async () => {
    useTranscriptStore.setState({
      config: buildTranslationTestConfig({
        translationLanguage: 'ja',
      }),
      segments: [{ id: '1', start: 0, end: 1, text: 'hello', isFinal: true }],
      sourceHistoryId: null,
      llmStates: {
        current: {
          ...useTranscriptStore.getState().defaultLlmState,
          isTranslationVisible: true,
        },
      },
    });
    (invoke as unknown as ReturnType<typeof vi.fn>).mockResolvedValue({
      taskId: 'translate-task-id',
      taskType: 'translate',
      jobHistoryId: null,
      segments: [
        { id: '1', start: 0, end: 1, text: 'hello', isFinal: true, translation: 'こんにちは' },
      ],
    });

    await translationService.translateCurrentTranscript();

    expect(useTranscriptStore.getState().segments[0]?.translation).toBe('こんにちは');
  });

  it('updates background history when the active record changes mid-translation', async () => {
    useTranscriptStore.setState({
      config: buildTranslationTestConfig({
        translationLanguage: 'zh',
      }),
      segments: [{ id: '1', start: 0, end: 1, text: 'hello', isFinal: true }],
      sourceHistoryId: 'history-a',
      llmStates: {
        'history-a': {
          ...useTranscriptStore.getState().defaultLlmState,
          isTranslationVisible: true,
        },
      },
    });

    mockListenToTranscriptLlmJobUpdates.mockImplementation(async (_taskId, _taskType, onUpdate) => {
      useTranscriptStore.setState({ sourceHistoryId: 'history-b' });
      await onUpdate({
        taskId: 'translate-task-id',
        taskType: 'translate',
        jobHistoryId: 'history-a',
        segments: [
          { id: '1', start: 0, end: 1, text: 'hello', isFinal: true, translation: '浣犲ソ' },
        ],
      });
      return vi.fn();
    });
    (invoke as unknown as ReturnType<typeof vi.fn>).mockResolvedValue({
      taskId: 'translate-task-id',
      taskType: 'translate',
      jobHistoryId: 'history-a',
      segments: [
        { id: '1', start: 0, end: 1, text: 'hello', isFinal: true, translation: '浣犲ソ' },
      ],
    });

    await translationService.translateCurrentTranscript();

    expect(invoke).toHaveBeenCalledWith('run_transcript_llm_job', {
      request: expect.objectContaining({
        taskId: 'translate-task-id',
        taskType: 'translate',
        jobHistoryId: 'history-a',
      }),
    });
    expect(historyService.loadTranscript).not.toHaveBeenCalled();
    expect(historyService.updateTranscript).not.toHaveBeenCalled();
    expect(mockCreateSnapshot).not.toHaveBeenCalled();
  });

  it('retries a saved transcript translation with the ledger target language', async () => {
    const segments = [{ id: '1', start: 0, end: 1, text: 'hello', isFinal: true }];
    useTranscriptStore.setState({
      config: buildTranslationTestConfig({
        translationLanguage: 'zh',
      }),
      segments: [],
      sourceHistoryId: null,
    });
    (invoke as unknown as ReturnType<typeof vi.fn>).mockResolvedValue({
      taskId: 'translate-task-id',
      taskType: 'translate',
      jobHistoryId: 'history-retry',
      segments: [{ ...segments[0], translation: 'こんにちは' }],
    });

    await translationService.retryTranslateTranscriptJob({
      segments,
      historyId: 'history-retry',
      targetLanguage: 'ja',
    });

    expect(invoke).toHaveBeenCalledWith('run_transcript_llm_job', {
      request: expect.objectContaining({
        taskId: 'translate-task-id',
        taskType: 'translate',
        jobHistoryId: 'history-retry',
        segments,
        targetLanguage: 'ja',
      }),
    });
    expect(historyService.updateTranscript).not.toHaveBeenCalled();
  });

  it('translates current transcript with explicit targetLanguage override', async () => {
    useTranscriptStore.setState({
      config: buildTranslationTestConfig({
        translationLanguage: 'zh',
      }),
      segments: [{ id: '1', start: 0, end: 1, text: 'hello', isFinal: true }],
      sourceHistoryId: null,
    });
    vi.mocked(invoke).mockResolvedValue({
      taskId: 'translate-task-id',
      taskType: 'translate',
      jobHistoryId: null,
      segments: [
        { id: '1', start: 0, end: 1, text: 'hello', isFinal: true, translation: '안녕하세요' },
      ],
    });

    await translationService.translateCurrentTranscript('ko');

    expect(invoke).toHaveBeenCalledWith('run_transcript_llm_job', {
      request: expect.objectContaining({
        taskId: 'translate-task-id',
        taskType: 'translate',
        targetLanguage: 'ko',
        targetLanguageName: 'Korean',
      }),
    });
  });

  it('passes customTerms as keywords and postProcessReplacements to run_transcript_llm_job for local-nmt', async () => {
    useProjectStore.setState({
      activeProjectId: 'proj-1',
      projects: [
        {
          id: 'proj-1',
          name: 'Project 1',
          description: '',
          createdAt: Date.now(),
          updatedAt: Date.now(),
          pipeline: {
            enabled: true,
            customTerms: ['AI => 人工智能', 'LLM => 大语言模型'],
            targetLanguage: 'zh',
            autoExport: false,
            autoPolish: false,
            autoTranslate: false,
            autoSummary: false,
          },
        },
      ],
    });

    useTranscriptStore.setState({
      config: buildTranslationTestConfig({
        translationLanguage: 'zh',
        llmSettings: {
          providers: {
            local: {
              apiHost: '',
              apiKey: '',
            },
          },
          models: {
            'opus-mt': {
              id: 'opus-mt',
              provider: 'local',
              model: 'opus-mt-en-zh',
            },
          },
          modelOrder: ['opus-mt'],
          selections: {
            translationModelId: 'opus-mt',
          },
        },
      }),
      segments: [{ id: '1', start: 0, end: 1, text: 'AI and LLM', isFinal: true }],
      sourceHistoryId: null,
    });

    vi.mocked(invoke).mockResolvedValue({
      taskId: 'translate-task-id',
      taskType: 'translate',
      jobHistoryId: null,
      segments: [
        { id: '1', start: 0, end: 1, text: 'AI and LLM', isFinal: true, translation: 'AI 和 LLM' },
      ],
    });

    await translationService.translateCurrentTranscript();
    expect(invoke).toHaveBeenCalledWith('run_transcript_llm_job', {
      request: expect.objectContaining({
        taskId: 'translate-task-id',
        taskType: 'translate',
        keywords: 'AI => 人工智能\nLLM => 大语言模型',
        postProcessReplacements: [
          {
            enabled: true,
            ignoreCase: false,
            rules: [
              { from: 'AI', to: '人工智能' },
              { from: 'LLM', to: '大语言模型' },
            ],
          },
        ],
      }),
    });

    const storeSegments = useTranscriptStore.getState().segments;
    expect(storeSegments[0].translation).toBe('AI 和 LLM');
  });

  it('translates single text via translateText helper', async () => {
    useTranscriptStore.setState({
      config: buildTranslationTestConfig({
        translationLanguage: 'zh',
      }),
    });

    vi.mocked(invoke).mockImplementation(async (command) => {
      if (command === 'translate_transcript_segments') {
        return [{ id: '1', translation: '你好，世界！' }];
      }
      return null;
    });

    const result = await translationService.translateText('Hello, world!', 'zh');
    expect(result).toBe('你好，世界！');
    expect(invoke).toHaveBeenCalledWith('translate_transcript_segments', {
      request: expect.objectContaining({
        targetLanguage: 'zh',
        segments: [{ id: '1', text: 'Hello, world!' }],
      }),
    });
  });

  it('toggles live translation and catches up existing segments when recording is active', async () => {
    useTranscriptRuntimeStore.setState({ isRecording: true });

    try {
      useTranscriptStore.setState({
        recordingSessionId: 'rec-session-1',
        sourceHistoryId: 'rec-session-1',
        segments: [
          { id: '1', start: 0, end: 1, text: 'Hello', isFinal: true },
          { id: '2', start: 1, end: 2, text: 'World', isFinal: false },
        ],
      });

      vi.mocked(invoke).mockResolvedValue(undefined);

      await translationService.translateCurrentTranscript('zh');

      expect(invoke).toHaveBeenCalledWith('toggle_live_translation', {
        enabled: true,
        sourceLang: 'en',
        targetLang: 'zh',
        catchupSegments: [expect.objectContaining({ id: '1', text: 'Hello', isFinal: true })],
      });

      expect(useTranscriptStore.getState().getLlmState('rec-session-1').isTranslationVisible).toBe(
        true
      );
    } finally {
      useTranscriptRuntimeStore.setState({ isRecording: false });
    }
  });

  it('does not toggle live translation when viewing a historical session while recording in background', async () => {
    useTranscriptRuntimeStore.setState({ isRecording: true });

    try {
      useTranscriptStore.setState({
        config: buildTranslationTestConfig({ translationLanguage: 'zh' }),
        recordingSessionId: 'live-recording-session',
        sourceHistoryId: 'historical-session-id',
        segments: [{ id: 'h1', start: 0, end: 1, text: 'Past speech', isFinal: true }],
      });

      vi.mocked(invoke).mockResolvedValue({
        taskId: 'translate-task-id',
      });

      await translationService.translateCurrentTranscript('zh');

      expect(invoke).not.toHaveBeenCalledWith('toggle_live_translation', expect.anything());
      expect(invoke).toHaveBeenCalledWith('run_transcript_llm_job', expect.anything());
    } finally {
      useTranscriptRuntimeStore.setState({ isRecording: false });
    }
  });

  it('applies out-of-order translation deltas before the full job result', async () => {
    const segments = ['one', 'two'].map((text, start) => ({
      id: text,
      text,
      start,
      end: start + 1,
      isFinal: true,
    }));
    useTranscriptStore.setState({
      config: buildTranslationTestConfig({ translationLanguage: 'zh' }),
      segments,
      sourceHistoryId: 'history-123',
    });
    let update: ((result: TranscriptLlmJobResult) => void) | undefined;
    mockListenToTranscriptLlmJobUpdates.mockImplementation(async (_taskId, _taskType, cb) => {
      update = cb;
      return () => {};
    });
    const translated = segments.map((s) => ({ ...s, translation: `translated ${s.id}` }));
    const result: TranscriptLlmJobResult = {
      taskId: 'task-1',
      taskType: 'translate',
      jobHistoryId: 'history-123',
      segments: translated,
    };
    const snapshots: (string | undefined)[][] = [];
    vi.mocked(invoke).mockImplementation(async (cmd) => {
      if (cmd !== 'run_transcript_llm_job') return null;
      for (const segment of [...translated].reverse()) {
        update?.({ ...result, segments: [segment] });
        snapshots.push(useTranscriptStore.getState().segments.map((s) => s.translation));
      }
      return result;
    });
    await translationService.translateCurrentTranscript();
    expect(snapshots).toEqual([
      [undefined, 'translated two'],
      ['translated one', 'translated two'],
    ]);
  });

  it('patches translations incrementally without overwriting newly added segments', async () => {
    useTranscriptStore.setState({
      config: buildTranslationTestConfig({ translationLanguage: 'zh' }),
      segments: [
        {
          id: '1',
          start: 0,
          end: 1,
          text: 'Segment 1',
          isFinal: true,
          draftTranslation: 'draft...',
        },
      ],
      sourceHistoryId: 'history-123',
    });

    let updateCallback: ((result: TranscriptLlmJobResult) => void) | undefined;
    mockListenToTranscriptLlmJobUpdates.mockImplementation(async (_taskId, _taskType, cb) => {
      updateCallback = cb;
      return () => {};
    });
    vi.mocked(invoke).mockImplementation(async (cmd) => {
      if (cmd === 'run_transcript_llm_job') {
        // While the job is running, a new segment is added to the store (e.g. from ASR)
        useTranscriptStore.getState().addSegment({
          start: 1,
          end: 2,
          text: 'Segment 2 (newly arrived)',
          isFinal: false,
        });

        // Job completes with translation for segment 1
        updateCallback?.({
          taskId: 'task-1',
          taskType: 'translate',
          jobHistoryId: 'history-123',
          segments: [
            { id: '1', start: 0, end: 1, text: 'Segment 1', isFinal: true, translation: '分段 1' },
          ],
        });

        return {
          taskId: 'task-1',
          taskType: 'translate',
          jobHistoryId: 'history-123',
          segments: [
            { id: '1', start: 0, end: 1, text: 'Segment 1', isFinal: true, translation: '分段 1' },
          ],
        };
      }
      return null;
    });

    await translationService.translateCurrentTranscript();

    const segments = useTranscriptStore.getState().segments;
    // Both segment 1 and segment 2 must still exist! Segment 2 was not wiped out.
    expect(segments.length).toBe(2);
    expect(segments[0].id).toBe('1');
    expect(segments[0].translation).toBe('分段 1');
    expect(segments[0].draftTranslation).toBeUndefined();
    expect(segments[1].text).toBe('Segment 2 (newly arrived)');
  });

  it('patches translations into the originating background session when switching tabs mid-job', async () => {
    useTranscriptStore.setState({
      config: buildTranslationTestConfig({
        translationLanguage: 'zh',
      }),
    });
    useCanonicalTranscriptStore.setState({
      activeSessionId: 'history-a',
      sessions: {
        default: { ...DEFAULT_SESSION_DATA },
        'history-a': {
          ...DEFAULT_SESSION_DATA,
          sourceHistoryId: 'history-a',
          segments: [{ id: '1', start: 0, end: 1, text: 'Hello', isFinal: true }],
        },
        'create-b': {
          ...DEFAULT_SESSION_DATA,
          sourceHistoryId: 'create-b',
          segments: [{ id: '2', start: 0, end: 1, text: 'Other tab', isFinal: true }],
        },
      },
    });

    mockListenToTranscriptLlmJobUpdates.mockImplementation(async (_taskId, _taskType, onUpdate) => {
      useCanonicalTranscriptStore.getState().activateSession('create-b');
      await onUpdate({
        taskId: 'translate-task-id',
        taskType: 'translate',
        jobHistoryId: 'history-a',
        segments: [
          { id: '1', start: 0, end: 1, text: 'Hello', isFinal: true, translation: '你好' },
        ],
      });
      return vi.fn();
    });
    (invoke as unknown as ReturnType<typeof vi.fn>).mockResolvedValue({
      taskId: 'translate-task-id',
      taskType: 'translate',
      jobHistoryId: 'history-a',
      segments: [{ id: '1', start: 0, end: 1, text: 'Hello', isFinal: true, translation: '你好' }],
    });

    await translationService.translateCurrentTranscript();

    expect(
      useCanonicalTranscriptStore.getState().sessions['history-a'].segments[0].translation
    ).toBe('你好');
    expect(
      useCanonicalTranscriptStore.getState().sessions['create-b'].segments[0].translation
    ).toBeUndefined();
    expect(
      useCanonicalTranscriptStore.getState().getLlmState('history-a').isTranslationVisible
    ).toBe(true);
  });

  it('patches translations to the originating unsaved session even if user switches to another unsaved session mid-job', async () => {
    useTranscriptStore.setState({
      config: buildTranslationTestConfig({
        translationLanguage: 'zh',
      }),
    });
    useCanonicalTranscriptStore.setState({
      activeSessionId: 'unsaved-a',
      sessions: {
        default: { ...DEFAULT_SESSION_DATA },
        'unsaved-a': {
          ...DEFAULT_SESSION_DATA,
          sourceHistoryId: null,
          segments: [{ id: '1', start: 0, end: 1, text: 'Hello A', isFinal: true }],
        },
        'unsaved-b': {
          ...DEFAULT_SESSION_DATA,
          sourceHistoryId: null,
          segments: [{ id: '2', start: 0, end: 1, text: 'Hello B', isFinal: true }],
        },
      },
    });

    mockListenToTranscriptLlmJobUpdates.mockImplementation(async (_taskId, _taskType, onUpdate) => {
      useCanonicalTranscriptStore.getState().activateSession('unsaved-b');
      await onUpdate({
        taskId: 'translate-task-id',
        taskType: 'translate',
        jobHistoryId: null,
        segments: [
          { id: '1', start: 0, end: 1, text: 'Hello A', isFinal: true, translation: '你好 A' },
        ],
      });
      return vi.fn();
    });
    (invoke as unknown as ReturnType<typeof vi.fn>).mockResolvedValue({
      taskId: 'translate-task-id',
      taskType: 'translate',
      jobHistoryId: null,
      segments: [
        { id: '1', start: 0, end: 1, text: 'Hello A', isFinal: true, translation: '你好 A' },
      ],
    });

    await translationService.translateCurrentTranscript();

    expect(
      useCanonicalTranscriptStore.getState().sessions['unsaved-a'].segments[0].translation
    ).toBe('你好 A');
    expect(
      useCanonicalTranscriptStore.getState().sessions['unsaved-b'].segments[0].translation
    ).toBeUndefined();
  });

  it('catches up persistence via commitSystemTranscriptUpdate when an unpersisted session saves mid-translation', async () => {
    const { useHistoryStore } = await import('../../stores/historyStore');
    const commitSystemTranscriptUpdate = vi.fn(async (id: string, segs: any[]) => {
      useCanonicalTranscriptStore.getState().setSegmentsForHistory(id, segs);
      return {} as any;
    });
    useHistoryStore.setState({ commitSystemTranscriptUpdate } as any);

    useTranscriptStore.setState({
      config: buildTranslationTestConfig({
        translationLanguage: 'zh',
      }),
    });
    useCanonicalTranscriptStore.setState({
      activeSessionId: 'draft-rec-1',
      sessions: {
        default: { ...DEFAULT_SESSION_DATA },
        'draft-rec-1': {
          ...DEFAULT_SESSION_DATA,
          sourceHistoryId: null,
          segments: [
            { id: '1', start: 0, end: 1, text: 'Hello', isFinal: true },
            { id: '2', start: 1, end: 2, text: 'Keep edited line', isFinal: true },
          ],
        },
        'other-history': {
          ...DEFAULT_SESSION_DATA,
          sourceHistoryId: 'other-history',
          segments: [{ id: 'x', start: 0, end: 1, text: 'Other', isFinal: true }],
        },
      },
    });

    vi.mocked(invoke).mockImplementation(async (cmd) => {
      if (cmd === 'run_transcript_llm_job') {
        useCanonicalTranscriptStore
          .getState()
          .syncSavedRecordingMeta(
            'Saved Recording',
            'history-late',
            'system:mic',
            null,
            'draft-rec-1'
          );
        useCanonicalTranscriptStore.getState().activateSession('other-history');
        return {
          taskId: 'translate-task-id',
          taskType: 'translate',
          jobHistoryId: null,
          segments: [
            { id: '1', start: 0, end: 1, text: 'Hello', isFinal: true, translation: '你好' },
          ],
        };
      }
      return null;
    });

    await translationService.translateCurrentTranscript();

    const draftSegments = useCanonicalTranscriptStore.getState().sessions['draft-rec-1'].segments;
    expect(draftSegments[0].translation).toBe('你好');
    expect(draftSegments[1].text).toBe('Keep edited line');
    expect(commitSystemTranscriptUpdate).toHaveBeenCalledWith('history-late', [
      expect.objectContaining({ id: '1', translation: '你好' }),
      expect.objectContaining({ id: '2', text: 'Keep edited line' }),
    ]);
  });
});
