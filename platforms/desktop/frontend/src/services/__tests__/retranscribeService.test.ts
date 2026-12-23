import { beforeEach, describe, expect, it, vi } from 'vitest';
import { type HistoryState, useHistoryStore } from '../../stores/historyStore';
import {
  DEFAULT_SESSION_DATA,
  useTranscriptStore as useCanonicalTranscriptStore,
} from '../../stores/transcriptStore';
import {
  resetTranscriptStores,
  useTranscriptStore,
} from '../../test-utils/transcriptStoreTestUtils';
import type { TranscriptSegment } from '../../types/transcript';
import { normalizeTranscriptSegments } from '../../utils/transcriptTiming';
import { asrConfigService } from '../asrConfigService';
import { historyService, isHistoryItemRetranscribable } from '../historyService';
import {
  buildRetranscribeConfigOverride,
  isRetranscribeSelectionConfigured,
} from '../retranscribeConfig';
import {
  RetranscribeAudioMissingError,
  RetranscribeCancelledError,
  RetranscribeConflictError,
  retranscribeService,
} from '../retranscribeService';
import { cancelBatchTask } from '../tauri/recognizer';
import { transcriptionService } from '../transcriptionService';

let mockEffectiveConfig: Record<string, unknown> = {
  batchModelPath: 'C:/models/asr.onnx',
  enableITN: true,
  language: 'zh',
  batchLanguage: 'ja',
  asr: {
    selections: {
      batch: {
        engine: 'local',
        mode: 'batch',
        modelId: 'sensevoice-small',
        modelPath: 'C:/models/asr.onnx',
      },
    },
    providers: {
      online: {
        'groq-whisper': {
          apiKey: 'gsk-test',
          model: 'whisper-large-v3',
        },
      },
    },
  },
};

vi.mock('../../stores/effectiveConfigStore', () => ({
  getEffectiveConfigSnapshot: () => mockEffectiveConfig,
  useEffectiveConfigStore: {
    getState: () => ({
      config: mockEffectiveConfig,
      syncConfig: vi.fn(),
    }),
    setState: vi.fn(),
    subscribe: vi.fn(() => () => undefined),
  },
}));

vi.mock('../historyService', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../historyService')>();
  return {
    ...actual,
    historyService: {
      ...actual.historyService,
      getAll: vi.fn(),
      getAudioAbsolutePath: vi.fn(),
      commitTranscriptEdit: vi.fn(),
    },
  };
});

vi.mock('../transcriptionService', () => ({
  transcriptionService: {
    setModelPath: vi.fn(),
    setEnableITN: vi.fn(),
    transcribeFile: vi.fn(),
  },
}));

vi.mock('../tauri/recognizer', () => ({
  cancelBatchTask: vi.fn().mockResolvedValue(undefined),
}));

vi.mock('../modelService', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../modelService')>();
  return {
    ...actual,
    modelService: {
      ...actual.modelService,
      getModelCatalogSnapshot: vi.fn().mockResolvedValue(null),
    },
  };
});

describe('isHistoryItemRetranscribable', () => {
  it('allows only complete, non-deleted items with available audio', () => {
    expect(
      isHistoryItemRetranscribable({
        status: 'complete',
        deletedAt: null,
        audioPath: 'a.wav',
        audioStatus: 'available',
      })
    ).toBe(true);
    expect(
      isHistoryItemRetranscribable({
        status: 'draft',
        deletedAt: null,
        audioPath: 'a.wav',
        audioStatus: 'available',
      })
    ).toBe(false);
    expect(
      isHistoryItemRetranscribable({
        status: 'complete',
        deletedAt: 123,
        audioPath: 'a.wav',
        audioStatus: 'available',
      })
    ).toBe(false);
    expect(
      isHistoryItemRetranscribable({
        status: 'complete',
        deletedAt: null,
        audioPath: 'a.wav',
        audioStatus: 'missing',
      })
    ).toBe(false);
    expect(
      isHistoryItemRetranscribable({
        status: 'complete',
        deletedAt: null,
        audioPath: 'a.wav',
        audioStatus: 'removed',
      })
    ).toBe(false);
    expect(
      isHistoryItemRetranscribable({
        status: 'complete',
        deletedAt: null,
        audioPath: '',
        audioStatus: 'available',
      })
    ).toBe(false);
  });
});

describe('RetranscribeService', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    resetTranscriptStores();
    mockEffectiveConfig = {
      batchModelPath: 'C:/models/asr.onnx',
      enableITN: true,
      language: 'zh',
      batchLanguage: 'ja',
      asr: {
        selections: {
          batch: {
            engine: 'local',
            mode: 'batch',
            modelId: 'sensevoice-small',
            modelPath: 'C:/models/asr.onnx',
          },
        },
        providers: {
          online: {
            'groq-whisper': {
              apiKey: 'gsk-test',
              model: 'whisper-large-v3',
            },
          },
        },
      },
    };
    vi.mocked(historyService.getAll).mockResolvedValue([
      {
        id: 'history-a',
        timestamp: 1,
        duration: 2,
        audioPath: 'history-a.wav',
        audioStatus: 'available',
        transcriptPath: 'history-a.json',
        title: 'History A',
        previewText: '',
        type: 'recording',
        searchContent: '',
        projectId: 'proj-1',
        status: 'complete',
      },
    ]);
    vi.mocked(historyService.getAudioAbsolutePath).mockResolvedValue('C:/audio/history-a.wav');
    vi.mocked(historyService.commitTranscriptEdit).mockResolvedValue({
      status: 'committed',
      item: {
        id: 'history-a',
        timestamp: 1,
        duration: 2,
        audioPath: 'history-a.wav',
        audioStatus: 'available',
        transcriptPath: 'history-a.json',
        title: 'History A',
        previewText: 'new text',
        type: 'recording',
        searchContent: '',
        projectId: 'proj-1',
        status: 'complete',
      },
      snapshot: {
        id: 'retranscribe-1',
        historyId: 'history-a',
        reason: 'retranscribe',
        createdAt: 2,
        segmentCount: 1,
      },
    });
    useHistoryStore.setState({
      items: [],
      commitTranscriptEdit: vi.fn((id, editSessionId, base, edited, reason) =>
        historyService.commitTranscriptEdit(id, editSessionId, base, edited, reason)
      ),
      setItemAudioStatus: vi.fn(),
      transcriptUpdateListeners: new Set(),
    } as Partial<HistoryState>);
  });

  it('commits atomically with retranscribe reason AFTER transcription succeeds', async () => {
    const originalSegments: TranscriptSegment[] = [
      { id: 'old-1', start: 0, end: 1, text: 'old text', isFinal: true },
    ];
    const nextSegments: TranscriptSegment[] = [
      { id: 'new-1', start: 0, end: 1, text: 'new text', isFinal: true },
    ];
    useTranscriptStore.setState({
      sourceHistoryId: 'history-a',
      segments: originalSegments,
    });
    vi.mocked(transcriptionService.transcribeFile).mockResolvedValue(nextSegments);

    await retranscribeService.retranscribeCurrentRecord();

    const transcribeOrder = vi.mocked(transcriptionService.transcribeFile).mock
      .invocationCallOrder[0];
    const retranscribeCommitIndex = vi
      .mocked(historyService.commitTranscriptEdit)
      .mock.calls.findIndex((call) => call[4] === 'retranscribe');
    expect(retranscribeCommitIndex).toBeGreaterThanOrEqual(0);
    const retranscribeCommitOrder = vi.mocked(historyService.commitTranscriptEdit).mock
      .invocationCallOrder[retranscribeCommitIndex];
    expect(transcribeOrder).toBeLessThan(retranscribeCommitOrder);
    expect(historyService.commitTranscriptEdit).toHaveBeenCalledWith(
      'history-a',
      expect.any(String),
      originalSegments,
      nextSegments,
      'retranscribe'
    );
    expect(useTranscriptStore.getState().segments).toEqual(
      normalizeTranscriptSegments(nextSegments)
    );
  });

  it('does not commit or leave a snapshot when transcription fails', async () => {
    vi.mocked(transcriptionService.transcribeFile).mockRejectedValue(new Error('ASR boom'));
    useTranscriptStore.setState({
      sourceHistoryId: 'history-a',
      segments: [{ id: 'old-1', start: 0, end: 1, text: 'old text', isFinal: true }],
    });

    await expect(retranscribeService.retranscribeCurrentRecord()).rejects.toThrow('ASR boom');
    const retranscribeCalls = vi
      .mocked(historyService.commitTranscriptEdit)
      .mock.calls.filter((call) => call[4] === 'retranscribe');
    expect(retranscribeCalls).toHaveLength(0);
  });

  it('throws RetranscribeConflictError when baseline changed during transcription', async () => {
    const nextSegments: TranscriptSegment[] = [
      { id: 'new-1', start: 0, end: 1, text: 'new text', isFinal: true },
    ];
    useTranscriptStore.setState({
      sourceHistoryId: 'history-a',
      segments: [{ id: 'old-1', start: 0, end: 1, text: 'old text', isFinal: true }],
    });
    vi.mocked(transcriptionService.transcribeFile).mockResolvedValue(nextSegments);
    vi.mocked(historyService.commitTranscriptEdit).mockResolvedValue({
      status: 'conflict',
      currentSegments: [{ id: 'edited-1', start: 0, end: 1, text: 'edited', isFinal: true }],
    });

    await expect(retranscribeService.retranscribeCurrentRecord()).rejects.toBeInstanceOf(
      RetranscribeConflictError
    );
  });

  it('allows online batch engine without batchModelPath and does not mutate global config', async () => {
    mockEffectiveConfig = {
      ...mockEffectiveConfig,
      batchModelPath: '',
      asr: {
        selections: {
          batch: {
            engine: 'online',
            mode: 'batch',
            modelId: null,
            modelPath: '',
            providerId: 'groq-whisper',
          },
        },
        providers: {
          online: {
            'groq-whisper': {
              apiKey: 'gsk-test',
              model: 'whisper-large-v3',
            },
          },
        },
      },
    };
    const nextSegments: TranscriptSegment[] = [
      { id: 'new-1', start: 0, end: 1, text: 'cloud text', isFinal: true },
    ];
    vi.mocked(transcriptionService.transcribeFile).mockResolvedValue(nextSegments);
    useTranscriptStore.setState({
      sourceHistoryId: 'history-a',
      segments: [{ id: 'old-1', start: 0, end: 1, text: 'old text', isFinal: true }],
    });

    const result = await retranscribeService.retranscribeCurrentRecord({
      retranscribeOptions: {
        modelSelectionKey: 'groq-whisper',
        language: 'en',
        enableItn: false,
        enableSpeakerDiarization: false,
      },
    });

    expect(result.status).toBe('committed');
    expect(transcriptionService.transcribeFile).toHaveBeenCalledWith(
      'C:/audio/history-a.wav',
      undefined,
      undefined,
      'en',
      undefined,
      expect.objectContaining({
        asr: expect.objectContaining({
          selections: expect.objectContaining({
            batch: expect.objectContaining({
              engine: 'online',
              providerId: 'groq-whisper',
            }),
          }),
        }),
      }),
      expect.any(Function),
      'proj-1',
      undefined,
      { enableItn: false, enableSpeakerDiarization: false }
    );
  });

  it('rejects missing audio files on disk and updates audio status', async () => {
    vi.mocked(historyService.getAudioAbsolutePath).mockResolvedValue(null);
    const setItemAudioStatus = vi.fn();
    useHistoryStore.setState({ setItemAudioStatus } as Partial<HistoryState>);
    useTranscriptStore.setState({
      sourceHistoryId: 'history-a',
      segments: [],
    });

    await expect(retranscribeService.retranscribeCurrentRecord()).rejects.toBeInstanceOf(
      RetranscribeAudioMissingError
    );
    expect(setItemAudioStatus).toHaveBeenCalledWith('history-a', 'missing');
    expect(transcriptionService.transcribeFile).not.toHaveBeenCalled();
  });

  it('cancels the active batch task when AbortSignal fires', async () => {
    const controller = new AbortController();
    useTranscriptStore.setState({
      sourceHistoryId: 'history-a',
      segments: [{ id: 'old-1', start: 0, end: 1, text: 'old text', isFinal: true }],
    });
    vi.mocked(transcriptionService.transcribeFile).mockImplementation(
      async (_path, _onProgress, _onSeg, _lang, _save, _cfg, onInstanceId) => {
        onInstanceId?.('batch-123');
        controller.abort();
        throw new Error('cancelled');
      }
    );

    await expect(
      retranscribeService.retranscribeCurrentRecord({ signal: controller.signal })
    ).rejects.toBeInstanceOf(RetranscribeCancelledError);
    expect(cancelBatchTask).toHaveBeenCalledWith('batch-123');
    const retranscribeCalls = vi
      .mocked(historyService.commitTranscriptEdit)
      .mock.calls.filter((call) => call[4] === 'retranscribe');
    expect(retranscribeCalls).toHaveLength(0);
  });

  it('writes retranscribed segments only to the originating history session when switching tabs mid-job', async () => {
    const originalSegments: TranscriptSegment[] = [
      { id: 'old-1', start: 0, end: 1, text: 'old text', isFinal: true },
    ];
    const nextSegments: TranscriptSegment[] = [
      { id: 'new-1', start: 0, end: 1, text: 'new text', isFinal: true },
    ];
    const otherSegments: TranscriptSegment[] = [
      { id: 'rec-1', start: 0, end: 1, text: 'live recording', isFinal: false },
    ];

    useCanonicalTranscriptStore.setState({
      activeSessionId: 'history-a',
      sessions: {
        default: { ...DEFAULT_SESSION_DATA },
        'history-a': {
          ...DEFAULT_SESSION_DATA,
          sourceHistoryId: 'history-a',
          segments: originalSegments,
        },
        'live-rec': {
          ...DEFAULT_SESSION_DATA,
          sourceHistoryId: 'live-rec',
          segments: otherSegments,
        },
      },
    });
    vi.mocked(transcriptionService.transcribeFile).mockImplementation(async () => {
      useCanonicalTranscriptStore.getState().activateSession('live-rec');
      return nextSegments;
    });

    await retranscribeService.retranscribeCurrentRecord();

    expect(useCanonicalTranscriptStore.getState().sessions['history-a'].segments).toEqual(
      normalizeTranscriptSegments(nextSegments)
    );
    expect(useCanonicalTranscriptStore.getState().sessions['live-rec'].segments).toEqual(
      otherSegments
    );
  });

  it('does not treat upstream errors containing abort/cancel text as cancellations when signal is not aborted', async () => {
    useTranscriptStore.setState({
      sourceHistoryId: 'history-a',
      segments: [{ id: 'old-1', start: 0, end: 1, text: 'old text', isFinal: true }],
    });
    vi.mocked(transcriptionService.transcribeFile).mockRejectedValue(
      new Error('Connection aborted by peer')
    );

    await expect(retranscribeService.retranscribeCurrentRecord()).rejects.toThrow(
      'Connection aborted by peer'
    );
  });

  it('returns false from isRetranscribeSelectionConfigured when catalog is null for a local model key', () => {
    expect(
      isRetranscribeSelectionConfigured(mockEffectiveConfig as never, 'sensevoice-small', null)
    ).toBe(false);
  });

  it('does not invoke transcribeFile if signal is aborted during preflight checks', async () => {
    const controller = new AbortController();
    useTranscriptStore.setState({
      sourceHistoryId: 'history-a',
      segments: [{ id: 'old-1', start: 0, end: 1, text: 'old text', isFinal: true }],
    });
    vi.mocked(historyService.getAudioAbsolutePath).mockImplementation(async () => {
      controller.abort();
      return 'C:/audio/history-a.wav';
    });

    await expect(
      retranscribeService.retranscribeCurrentRecord({ signal: controller.signal })
    ).rejects.toBeInstanceOf(RetranscribeCancelledError);
    expect(transcriptionService.transcribeFile).not.toHaveBeenCalled();
  });

  it('does not dispatch dependency downloads when checking selection configuration', () => {
    const downloadSpy = vi.fn();
    document.addEventListener('download-background-model', downloadSpy);
    try {
      const catalog = {
        models: [
          {
            id: 'sensevoice-small',
            name: 'SenseVoice Small',
            engine: 'sherpa-onnx',
            type: 'sensevoice',
            languages: ['zh'],
            languageMode: 'selectable',
            isInstalled: true,
            installPath: 'C:/models/asr.onnx',
          },
        ],
        selectionOptions: { streaming: [], batch: [] },
        modelPathById: { 'sensevoice-small': 'C:/models/asr.onnx' },
        modelIdByNormalizedPath: {},
        pathMatchTokens: [],
        dependencyRequestsByModelId: {
          'sensevoice-small': [
            { modelId: 'fsmn-vad', configKey: 'vad', isInstalled: false, installPath: '' },
          ],
        },
      } as never;

      expect(
        isRetranscribeSelectionConfigured(mockEffectiveConfig as never, 'sensevoice-small', catalog)
      ).toBe(true);
      expect(downloadSpy).not.toHaveBeenCalled();
    } finally {
      document.removeEventListener('download-background-model', downloadSpy);
    }
  });

  it('preserves explicit online sub-model id through resolveAsrTranscriptionRequest', () => {
    const baseConfig = {
      ...mockEffectiveConfig,
      batchModelPath: '',
      asr: {
        selections: {
          live: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
          caption: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
          voiceTyping: { engine: 'local', mode: 'streaming', modelId: null, modelPath: '' },
          batch: { engine: 'local', mode: 'batch', modelId: null, modelPath: '' },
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
    } as never;

    const override = buildRetranscribeConfigOverride(baseConfig, 'deepgram::nova-3', null);
    const request = asrConfigService.resolveAsrTranscriptionRequest(override, 'batch');
    expect(request.engine).toBe('online');
    if (request.engine === 'online') {
      expect(request.onlineProvider.providerId).toBe('deepgram');
      expect(request.onlineProvider.config.model).toBe('nova-3');
    }
  });
});
