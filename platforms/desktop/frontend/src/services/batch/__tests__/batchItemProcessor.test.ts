import { beforeEach, describe, expect, it, vi } from 'vitest';
import { DEFAULT_CONFIG } from '../../../stores/configStore';
import { useEmbyHistoryStore } from '../../../stores/embyHistoryStore';
import type { BatchQueueItem } from '../../../types/batchQueue';
import type { AppConfig } from '../../../types/config';
import type { HistoryItem } from '../../../types/history';
import type { TranscriptSegment } from '../../../types/transcript';
import type { AsrTranscriptionRequest } from '../../asrConfigService';
import { addLlmModel, setFeatureModelSelection } from '../../llm/state';
import {
  downloadMediaServerAudio,
  syncMediaServerSubtitles,
} from '../../mediaServer/mediaServerService';

const downloadEmbyAudio = downloadMediaServerAudio;
const syncEmbySubtitles = syncMediaServerSubtitles;

import { remove } from '../../tauri/platform/fs';
import {
  BatchItemProcessor,
  type BatchItemProcessorPorts,
  mergeResumedSegments,
} from '../batchItemProcessor';
import { updateBatchTranslation } from '../batchTranslationRuntime';

vi.mock('@tauri-apps/api/path', () => ({
  tempDir: vi.fn(() => Promise.resolve('/tmp')),
  join: vi.fn((...args: string[]) => Promise.resolve(args.join('/'))),
}));

vi.mock('../../tauri/platform/fs', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../tauri/platform/fs')>();
  return {
    ...actual,
    remove: vi.fn(() => Promise.resolve()),
  };
});
vi.mock('../../mediaServer/mediaServerService', () => ({
  downloadMediaServerAudio: vi.fn().mockResolvedValue('/tmp/downloaded_emby.mp3'),
  resolveMediaServerAudioSource: vi.fn(),
  syncMediaServerSubtitles: vi.fn().mockResolvedValue(undefined),
}));

describe('BatchItemProcessor', () => {
  let mockPorts: BatchItemProcessorPorts;
  let processor: BatchItemProcessor;

  beforeEach(() => {
    mockPorts = {
      transcriptionService: {
        transcribeFile: vi
          .fn()
          .mockResolvedValue([{ id: 'seg-1', start: 0, end: 10, text: 'Raw transcription' }]),
        setModelPath: vi.fn(),
        setEnableITN: vi.fn(),
      } as unknown as BatchItemProcessorPorts['transcriptionService'],
      historyService: {
        prepareAudio: vi.fn().mockResolvedValue({
          token: 'audio-token',
          audioAbsolutePath: '/history/.audio-jobs/audio-token/audio.wav',
        }),
        discardAudio: vi.fn().mockResolvedValue(undefined),
        saveImportedFileToProject: vi.fn().mockResolvedValue({
          id: 'hist-1',
          title: 'Imported',
          duration: 10,
        }),
        saveImportedFile: vi.fn().mockResolvedValue({
          id: 'hist-1',
          title: 'Imported',
          duration: 10,
        }),
      } as unknown as BatchItemProcessorPorts['historyService'],
      polishService: {} as unknown as BatchItemProcessorPorts['polishService'],
      translationService: {
        translateSegmentsWithConfig: vi.fn().mockResolvedValue([]),
      } as unknown as BatchItemProcessorPorts['translationService'],
      summaryService: {
        persistSummary: vi.fn().mockResolvedValue(undefined),
      } as unknown as BatchItemProcessorPorts['summaryService'],
      exportTranscriptToDirectory: vi.fn(),
      asrConfigService: {
        resolveAsrTranscriptionRequest: vi.fn().mockReturnValue({
          engine: 'online',
          mode: 'batch',
          providerId: 'volcengine-doubao',
        }),
        isAsrRequestConfigured: vi.fn().mockReturnValue(true),
      } as unknown as BatchItemProcessorPorts['asrConfigService'],
      useHistoryStore: {
        getState: vi.fn().mockReturnValue({
          addItem: vi.fn(),
          updateTranscript: vi.fn(),
          updateItemMeta: vi.fn().mockResolvedValue(undefined),
        }),
      } as unknown as BatchItemProcessorPorts['useHistoryStore'],
      useProjectStore: {
        getState: vi.fn().mockReturnValue({
          projects: [
            {
              id: 'proj-1',
              name: 'My Project',
              pipeline: {
                enabled: true,
                autoPolish: true,
                polishPresetId: 'proj-preset',
                autoTranslate: false,
                autoSummary: false,
                autoExport: false,
              },
            },
          ],
          getProjectById: vi.fn().mockReturnValue({ id: 'proj-1' }),
        }),
      } as unknown as BatchItemProcessorPorts['useProjectStore'],
      pipelineExecutionEngine: {
        execute: vi.fn().mockResolvedValue({
          segments: [{ id: 'seg-1', start: 0, end: 10, text: 'Polished transcription' }],
        }),
      } as unknown as BatchItemProcessorPorts['pipelineExecutionEngine'],
      downloadMediaServerAudio,
    };

    processor = new BatchItemProcessor(mockPorts);
  });

  it('publishes an already imported ASR snapshot without rewriting or replacing it twice', async () => {
    const store = mockPorts.useHistoryStore.getState();
    store.publishSystemTranscript = vi.fn();
    store.commitSystemTranscriptUpdate = vi.fn();
    const original = { id: 's', text: 'AA', start: 0, end: 1, isFinal: true };
    vi.mocked(mockPorts.transcriptionService.transcribeFile).mockImplementationOnce(
      async (_path, _progress, onSegment) => {
        onSegment?.(original);
        return [original];
      }
    );
    const updateSegments = vi.fn();
    await processor.processBatchQueueItem({
      item: {
        id: 'new',
        filename: 'new.wav',
        filePath: '/new.wav',
        progress: 0,
        projectId: null,
        status: 'pending',
        segments: [],
      },
      config: { ...DEFAULT_CONFIG, dictionaryContent: 'global:\n  - A -> AA\n' },
      callbacks: {
        updateStatus: vi.fn(),
        updateSegments,
        onHistorySaved: vi.fn(),
        onExportComplete: vi.fn(),
        isActiveItem: () => true,
        isCancelRequested: () => false,
        onInstanceIdAssigned: vi.fn(),
      },
    });
    expect(updateSegments.mock.calls[0][0][0].text).toBe('AA');
    expect(store.publishSystemTranscript).toHaveBeenCalledWith('hist-1', [
      expect.objectContaining({ text: 'AA' }),
    ]);
    expect(store.commitSystemTranscriptUpdate).not.toHaveBeenCalled();
    expect(store.updateTranscript).not.toHaveBeenCalled();
  });

  it('delegates post-processing to pipelineExecutionEngine with project pipeline', async () => {
    const item: BatchQueueItem = {
      id: 'queue-1',
      filename: 'audio.mp3',
      filePath: '/path/audio.mp3',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: 'proj-1',
      pipelineSnapshot: {
        isProjectPipeline: true,
        enabled: true,
        autoPolish: true,
        polishPresetId: 'proj-preset',
        autoTranslate: false,
        autoSummary: false,
        autoExport: false,
      },
    };

    const config: AppConfig = {
      language: 'en',
      enableITN: true,
      polishPresetId: 'global-preset',
    } as unknown as AppConfig;

    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
    };

    await processor.processBatchQueueItem({ item, config, callbacks });

    expect(mockPorts.pipelineExecutionEngine?.execute).toHaveBeenCalledWith(
      expect.objectContaining({
        historyId: 'hist-1',
        pipeline: expect.objectContaining({
          polishPresetId: 'proj-preset',
          autoPolish: true,
        }),
      })
    );
  });

  it('uses batchLanguage when transcribing batch file', async () => {
    const item: BatchQueueItem = {
      id: 'queue-batch-lang',
      filename: 'audio.mp3',
      filePath: '/path/audio.mp3',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
    };

    const config = {
      ...DEFAULT_CONFIG,
      language: 'zh',
      batchLanguage: 'ja',
    };

    const callbacks = {
      updateStatus: vi.fn(),
      updateProgress: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
    };

    await processor.processBatchQueueItem({ item, config, callbacks });

    expect(mockPorts.transcriptionService.transcribeFile).toHaveBeenCalledWith(
      '/path/audio.mp3',
      expect.any(Function),
      expect.any(Function),
      'ja',
      '/history/.audio-jobs/audio-token/audio.wav',
      config,
      expect.any(Function),
      null,
      expect.any(Function)
    );
  });

  it('does not save history when cancellation error occurs', async () => {
    const item: BatchQueueItem = {
      id: 'queue-cancel',
      filename: 'audio.mp3',
      filePath: '/path/audio.mp3',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
    };

    const config: AppConfig = {
      language: 'en',
    } as unknown as AppConfig;

    vi.mocked(mockPorts.transcriptionService.transcribeFile).mockRejectedValue(
      new Error('Task cancelled.')
    );

    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(true),
      onInstanceIdAssigned: vi.fn(),
    };

    await expect(processor.processBatchQueueItem({ item, config, callbacks })).rejects.toThrow(
      'Task cancelled.'
    );

    expect(mockPorts.historyService.saveImportedFile).not.toHaveBeenCalled();
    expect(mockPorts.historyService.saveImportedFileToProject).not.toHaveBeenCalled();
    expect(callbacks.onHistorySaved).not.toHaveBeenCalled();
  });

  it('preserves custom alias when saving stream history item', async () => {
    const updateItemMetaMock = vi.fn().mockResolvedValue(undefined);
    vi.mocked(mockPorts.useHistoryStore.getState).mockReturnValue({
      addItem: vi.fn(),
      updateTranscript: vi.fn(),
      updateItemMeta: updateItemMetaMock,
    } as unknown as never);

    const item: BatchQueueItem = {
      id: 'queue-stream-1',
      filename: 'Custom Podcast Title',
      filePath: 'https://example.com/audio/stream.mp3',
      sourceType: 'url_stream',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
    };

    const config: AppConfig = { language: 'en' } as unknown as AppConfig;
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
    };

    await processor.processBatchQueueItem({ item, config, callbacks });

    expect(updateItemMetaMock).toHaveBeenCalledWith('hist-1', {
      title: 'Custom Podcast Title',
    });
    expect(callbacks.onHistorySaved).toHaveBeenCalledWith(
      expect.objectContaining({
        id: 'hist-1',
        title: 'Custom Podcast Title',
      })
    );
  });

  it('gracefully completes and executes pipeline when stream is stopped via Finish and Save', async () => {
    const item: BatchQueueItem = {
      id: 'queue-stream-finish',
      filename: 'Live Stream',
      filePath: 'https://live.example.com/stream.m3u8',
      sourceType: 'url_stream',
      status: 'processing',
      progress: 50,
      segments: [],
      projectId: null,
    };

    const config: AppConfig = { language: 'en' } as unknown as AppConfig;

    // Simulate transcribeFile streaming chunks and then terminating on cancelBatchTask
    vi.mocked(mockPorts.transcriptionService.transcribeFile).mockImplementation(
      async (_input, _onProgress, onSegment) => {
        if (onSegment) {
          onSegment({ id: 'seg-1', start: 0, end: 5, text: 'Stream speech chunk', isFinal: true });
        }
        throw new Error('Task cancelled.');
      }
    );

    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false), // User did NOT cancel the queue item
      onInstanceIdAssigned: vi.fn(),
    };

    await expect(
      processor.processBatchQueueItem({ item, config, callbacks })
    ).resolves.toBeUndefined();
    expect(mockPorts.historyService.saveImportedFileToProject).toHaveBeenCalled();
    expect(callbacks.onHistorySaved).toHaveBeenCalled();
    expect(mockPorts.pipelineExecutionEngine?.execute).toHaveBeenCalledWith(
      expect.objectContaining({
        segments: [
          expect.objectContaining({
            id: 'seg-1',
            timing: expect.objectContaining({ level: 'segment' }),
          }),
        ],
      })
    );
  });

  it('rethrows Task cancelled when stream is cancelled with zero segments', async () => {
    const item: BatchQueueItem = {
      id: 'queue-stream-empty',
      filename: 'Empty Stream',
      filePath: 'https://live.example.com/empty.m3u8',
      sourceType: 'url_stream',
      status: 'processing',
      progress: 0,
      segments: [],
      projectId: null,
    };

    const config: AppConfig = { language: 'en' } as unknown as AppConfig;

    vi.mocked(mockPorts.transcriptionService.transcribeFile).mockRejectedValue(
      new Error('Task cancelled.')
    );

    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
    };

    await expect(processor.processBatchQueueItem({ item, config, callbacks })).rejects.toThrow(
      'Task cancelled.'
    );
    expect(mockPorts.historyService.saveImportedFileToProject).not.toHaveBeenCalled();
    expect(callbacks.onInstanceIdAssigned).toHaveBeenCalledWith(null);
  });

  it('passes managed processed audio when retainAudio is true for stream', async () => {
    const item: BatchQueueItem = {
      id: 'queue-stream-retain',
      filename: 'Retained Audio Stream',
      filePath: 'https://live.example.com/audio.m3u8',
      sourceType: 'url_stream',
      retainAudio: true,
      status: 'processing',
      progress: 0,
      segments: [],
      projectId: null,
    };

    const config: AppConfig = { language: 'en' } as unknown as AppConfig;
    vi.mocked(mockPorts.asrConfigService.resolveAsrTranscriptionRequest).mockReturnValue({
      engine: 'local',
      mode: 'batch',
      modelPath: '/path/to/model',
    } as unknown as AsrTranscriptionRequest);

    vi.mocked(mockPorts.transcriptionService.transcribeFile).mockResolvedValue([
      { id: 'seg-1', start: 0, end: 2, text: 'Hello', isFinal: true },
    ]);

    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
    };

    await processor.processBatchQueueItem({ item, config, callbacks });

    expect(mockPorts.historyService.saveImportedFileToProject).toHaveBeenCalledWith(
      'https://live.example.com/audio.m3u8',
      expect.any(Array),
      2,
      undefined,
      null,
      'queue-stream-retain',
      { mode: 'managed', token: 'audio-token' }
    );
  });

  it('downloads audio and uploads subtitles when embyContext is present', async () => {
    const item: BatchQueueItem = {
      id: 'queue-emby-1',
      filename: 'Emby Movie',
      filePath: '',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      embyContext: {
        serverId: 'server-1',
        serverUrl: 'http://localhost:8096',
        itemId: 'movie-1',
        itemName: 'Emby Movie',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
        existingExternalSubtitleIndex: 2,
      },
    };

    const config: AppConfig = { language: 'auto' } as unknown as AppConfig;
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
      updateFilePath: vi.fn(),
    };

    await processor.processBatchQueueItem({ item, config, callbacks });

    expect(downloadMediaServerAudio).toHaveBeenCalledWith('movie-1', 1, 'server-1');
    expect(syncEmbySubtitles).toHaveBeenCalledWith(
      expect.anything(),
      expect.objectContaining({
        itemId: 'movie-1',
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      }),
      { deleteExistingIndex: 2 }
    );
    expect(useEmbyHistoryStore.getState().getContext('hist-1')).toEqual(item.embyContext);
    expect(mockPorts.useHistoryStore.getState().updateItemMeta).toHaveBeenCalledWith('hist-1', {
      title: 'Emby Movie',
      icon: 'system:emby',
    });
    expect(callbacks.onHistorySaved).toHaveBeenCalledWith(
      expect.objectContaining({
        id: 'hist-1',
        icon: 'system:emby',
      })
    );
    expect(callbacks.updateFilePath).toHaveBeenCalledWith('/tmp/downloaded_emby.mp3');
    expect(callbacks.updateFilePath).toHaveBeenLastCalledWith('');
    expect(item.filePath).toBe('');
    expect(remove).toHaveBeenCalledWith('/tmp/downloaded_emby.mp3');
    expect(mockPorts.pipelineExecutionEngine?.execute).toHaveBeenCalledWith(
      expect.objectContaining({
        pipeline: expect.objectContaining({
          autoTranslate: true,
          targetLanguage: 'zh-CN',
        }),
      })
    );
  });

  it('does not mutate historyItem in memory when updateItemMeta fails', async () => {
    const { downloadMediaServerAudio } = await import('../../mediaServer/mediaServerService');
    vi.mocked(downloadMediaServerAudio).mockResolvedValue('/tmp/downloaded_jf.mp3');
    vi.mocked(mockPorts.useHistoryStore.getState().updateItemMeta).mockRejectedValueOnce(
      new Error('db write failed')
    );

    const item: BatchQueueItem = {
      id: 'batch-jf-meta-fail',
      filePath: '',
      filename: 'Jellyfin Episode',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      embyContext: {
        serverId: 'srv-jf',
        serverType: 'jellyfin',
        serverUrl: 'http://localhost:8096',
        itemId: 'jf-1',
        itemName: 'Jellyfin Episode',
        audioStreamIndex: 0,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      },
    };

    const config: AppConfig = { language: 'auto' } as unknown as AppConfig;
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
      updateFilePath: vi.fn(),
    };

    await processor.processBatchQueueItem({ item, config, callbacks });

    expect(callbacks.onHistorySaved).toHaveBeenCalledWith(
      expect.objectContaining({
        id: 'hist-1',
        title: 'Imported',
      })
    );
    const savedArg = callbacks.onHistorySaved.mock.calls[0][0];
    expect(savedArg.icon).toBeUndefined();
  });
  it('propagates subtitle upload error when uploadEmbySubtitle fails', async () => {
    const item: BatchQueueItem = {
      id: 'batch-emby-fail',
      filename: 'Emby Movie Fail',
      filePath: '/tmp/audio.mp3',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      embyContext: {
        serverId: 'server-1',
        serverUrl: 'http://localhost:8096',
        itemId: 'movie-fail',
        itemName: 'Emby Movie Fail',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      },
    };

    const config: AppConfig = { language: 'auto' } as unknown as AppConfig;
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
    };

    vi.mocked(syncEmbySubtitles).mockRejectedValueOnce(new Error('Network error on upload'));

    await expect(processor.processBatchQueueItem({ item, config, callbacks })).rejects.toThrow(
      'Network error on upload'
    );
    expect(item.errorStage).toBe('upload');
    expect(item.segments.length).toBeGreaterThan(0);
  });

  it('fast-paths upload retry without invoking audio download or transcription', async () => {
    const existingSegments = [
      { id: 'seg-1', start: 0, end: 2, text: 'Hello from previous transcription', isFinal: true },
    ];
    const item: BatchQueueItem = {
      id: 'batch-emby-fastpath',
      filename: 'Emby Movie Fastpath',
      filePath: '/tmp/audio.mp3',
      status: 'pending',
      progress: 0,
      segments: existingSegments,
      projectId: null,
      errorStage: 'upload',
      embyContext: {
        serverId: 'server-1',
        serverUrl: 'http://localhost:8096',
        itemId: 'movie-fastpath',
        itemName: 'Emby Movie Fastpath',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      },
    };

    const config: AppConfig = { language: 'auto' } as unknown as AppConfig;
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
    };

    vi.mocked(downloadEmbyAudio).mockClear();
    vi.mocked(mockPorts.transcriptionService.transcribeFile).mockClear();
    vi.mocked(syncEmbySubtitles).mockClear();
    vi.mocked(syncEmbySubtitles).mockResolvedValueOnce();

    await processor.processBatchQueueItem({ item, config, callbacks });

    expect(downloadEmbyAudio).not.toHaveBeenCalled();
    expect(mockPorts.transcriptionService.transcribeFile).not.toHaveBeenCalled();
    expect(syncEmbySubtitles).toHaveBeenCalledWith(
      existingSegments,
      expect.objectContaining({ itemId: 'movie-fastpath', targetLanguage: 'zh-CN' }),
      expect.anything()
    );
    expect(item.errorStage).toBeUndefined();
  });

  it('drops stale existingExternalSubtitleIndex when retrying failed upload', async () => {
    const existingSegments = [
      { id: 'seg-1', start: 0, end: 2, text: 'Hello', translation: '你好', isFinal: true },
    ];
    const item: BatchQueueItem = {
      id: 'batch-emby-retry-stale-index',
      filename: 'Emby Movie Retry',
      filePath: '',
      status: 'pending',
      progress: 95,
      segments: existingSegments,
      projectId: null,
      errorStage: 'upload',
      mediaServerContext: {
        serverId: 'server-1',
        serverType: 'emby',
        serverUrl: 'http://localhost:8096',
        itemId: 'movie-retry',
        itemName: 'Emby Movie Retry',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
        existingExternalSubtitleIndex: 5,
      },
    };

    const config: AppConfig = { language: 'auto' } as unknown as AppConfig;
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
    };

    vi.mocked(syncEmbySubtitles).mockClear();
    vi.mocked(syncEmbySubtitles).mockResolvedValueOnce();

    await processor.processBatchQueueItem({ item, config, callbacks });

    expect(syncEmbySubtitles).toHaveBeenCalledWith(
      existingSegments,
      expect.objectContaining({
        itemId: 'movie-retry',
        targetLanguage: 'zh-CN',
        existingExternalSubtitleIndex: undefined,
      }),
      { deleteExistingIndex: undefined }
    );
    expect(item.errorStage).toBeUndefined();
  });

  it('prioritizes downloadEmbyAudio even when streamUrl is present', async () => {
    const item: BatchQueueItem = {
      id: 'batch-emby-stream',
      filename: 'Emby Movie Stream',
      filePath: '',
      sourceType: 'url_stream',
      streamUrl:
        'http://localhost:8096/Videos/movie-stream/stream.mkv?Static=true&MediaSourceId=mediasource_1',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      embyContext: {
        serverId: 'server-1',
        serverUrl: 'http://localhost:8096',
        itemId: 'movie-stream',
        itemName: 'Emby Movie Stream',
        audioStreamIndex: 2,
        subtitleMode: 'pure_translation',
        targetLanguage: 'zh-CN',
      },
    };

    const config: AppConfig = { language: 'auto' } as unknown as AppConfig;
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
      updateFilePath: vi.fn(),
    };

    vi.mocked(downloadEmbyAudio).mockClear();
    vi.mocked(downloadEmbyAudio).mockResolvedValueOnce('/tmp/downloaded_emby.mp3');
    vi.mocked(mockPorts.transcriptionService.transcribeFile).mockClear();
    vi.mocked(syncEmbySubtitles).mockClear();
    vi.mocked(syncEmbySubtitles).mockResolvedValueOnce();

    await processor.processBatchQueueItem({ item, config, callbacks });

    expect(downloadEmbyAudio).toHaveBeenCalledWith('movie-stream', 2, 'server-1');
    expect(mockPorts.transcriptionService.transcribeFile).toHaveBeenCalled();
    expect(vi.mocked(mockPorts.transcriptionService.transcribeFile).mock.calls[0][0]).toBe(
      '/tmp/downloaded_emby.mp3'
    );
  });

  it('falls back to streamUrl if downloadEmbyAudio fails and streamUrl is present', async () => {
    const item: BatchQueueItem = {
      id: 'batch-emby-fallback-stream',
      filename: 'Emby Movie Fallback',
      filePath: '',
      sourceType: 'url_stream',
      streamUrl:
        'http://localhost:8096/Videos/movie-fallback/stream.mkv?Static=true&MediaSourceId=mediasource_1',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      embyContext: {
        serverId: 'server-1',
        serverUrl: 'http://localhost:8096',
        itemId: 'movie-fallback',
        itemName: 'Emby Movie Fallback',
        audioStreamIndex: 1,
        subtitleMode: 'pure_translation',
        targetLanguage: 'zh-CN',
      },
    };

    const config: AppConfig = { language: 'auto' } as unknown as AppConfig;
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
      updateFilePath: vi.fn(),
    };

    vi.mocked(downloadEmbyAudio).mockClear();
    vi.mocked(downloadEmbyAudio).mockRejectedValueOnce(
      new Error('Audio stream transcoding unavailable')
    );
    vi.mocked(mockPorts.transcriptionService.transcribeFile).mockClear();
    vi.mocked(syncEmbySubtitles).mockClear();
    vi.mocked(syncEmbySubtitles).mockResolvedValueOnce();

    await processor.processBatchQueueItem({ item, config, callbacks });

    expect(downloadEmbyAudio).toHaveBeenCalledWith('movie-fallback', 1, 'server-1');
    expect(mockPorts.transcriptionService.transcribeFile).toHaveBeenCalled();
    expect(vi.mocked(mockPorts.transcriptionService.transcribeFile).mock.calls[0][0]).toBe(
      'http://localhost:8096/Videos/movie-fallback/stream.mkv?Static=true&MediaSourceId=mediasource_1'
    );
  });

  it('executes downloadEmbyAudio before transcription and uses downloadedPath when streamUrl is absent', async () => {
    const item: BatchQueueItem = {
      id: 'batch-emby-precedence',
      filename: 'Emby Movie Precedence',
      filePath: '',
      sourceType: 'file',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      embyContext: {
        serverId: 'server-1',
        serverUrl: 'http://localhost:8096',
        itemId: 'movie-prec',
        itemName: 'Emby Movie Precedence',
        audioStreamIndex: 2,
        subtitleMode: 'pure_translation',
        targetLanguage: 'zh-CN',
      },
    };

    const config: AppConfig = { language: 'auto' } as unknown as AppConfig;
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
      updateFilePath: vi.fn(),
    };

    vi.mocked(downloadEmbyAudio).mockClear();
    vi.mocked(downloadEmbyAudio).mockResolvedValueOnce('/tmp/downloaded-track.mp3');
    vi.mocked(mockPorts.transcriptionService.transcribeFile).mockClear();
    vi.mocked(syncEmbySubtitles).mockClear();
    vi.mocked(syncEmbySubtitles).mockResolvedValueOnce();

    await processor.processBatchQueueItem({ item, config, callbacks });

    expect(downloadMediaServerAudio).toHaveBeenCalledWith('movie-prec', 2, 'server-1');
    expect(callbacks.updateFilePath).toHaveBeenCalledWith('/tmp/downloaded-track.mp3');
    expect(callbacks.updateFilePath).toHaveBeenLastCalledWith('');
    expect(item.filePath).toBe('');
    expect(mockPorts.transcriptionService.transcribeFile).toHaveBeenCalled();
    expect(vi.mocked(mockPorts.transcriptionService.transcribeFile).mock.calls[0][0]).toBe(
      '/tmp/downloaded-track.mp3'
    );
    expect(remove).toHaveBeenCalledWith('/tmp/downloaded-track.mp3');
  });

  it('correctly maps existingExternalSubtitleIndex to target language in separate_tracks mode', async () => {
    const item: BatchQueueItem = {
      id: 'queue-emby-sep',
      filename: 'Emby Movie Separate',
      filePath: '/tmp/audio.mp3',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      embyContext: {
        serverId: 'server-1',
        serverUrl: 'http://localhost:8096',
        itemId: 'movie-sep',
        itemName: 'Emby Movie Separate',
        audioStreamIndex: 1,
        subtitleMode: 'separate_tracks',
        sourceLanguage: 'en',
        targetLanguage: 'zh-CN',
        existingExternalSubtitleIndex: 5,
      },
    };

    const config: AppConfig = { language: 'auto' } as unknown as AppConfig;
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
    };

    await processor.processBatchQueueItem({ item, config, callbacks });

    expect(syncEmbySubtitles).toHaveBeenCalledWith(
      expect.anything(),
      expect.objectContaining({
        itemId: 'movie-sep',
        subtitleMode: 'separate_tracks',
        sourceLanguage: 'en',
        targetLanguage: 'zh-CN',
      }),
      { deleteExistingIndex: 5 }
    );
  });

  it.each(['error', 'cancel', 'empty'])(
    'preserves prior transcript when a retry ends with %s',
    async (outcome) => {
      const original = [
        { id: 'saved', start: 0, end: 60, text: 'Previously saved', isFinal: true },
      ];
      const item: BatchQueueItem = {
        id: 'retry',
        filename: 'Movie',
        filePath: '',
        sourceType: 'url_stream',
        streamUrl: 'https://media.local/movie',
        status: 'pending',
        progress: 0,
        projectId: null,
        historyId: 'prior',
        segments: original,
      };
      const commit = vi.fn().mockResolvedValue(undefined);
      vi.mocked(mockPorts.useHistoryStore.getState).mockReturnValue({
        ...mockPorts.useHistoryStore.getState(),
        commitSystemTranscriptUpdate: commit,
      });
      let cancelled = false;
      vi.mocked(mockPorts.transcriptionService.transcribeFile).mockImplementationOnce(
        async (_source, _progress, onSegment) => {
          onSegment?.({ id: 'partial', start: 0, end: 2, text: 'Incomplete', isFinal: true });
          if (outcome === 'empty') return [];
          cancelled = outcome === 'cancel';
          throw new Error(cancelled ? 'Task cancelled.' : 'Stream failed');
        }
      );
      const updateSegments = vi.fn();
      await expect(
        processor.processBatchQueueItem({
          item,
          config: DEFAULT_CONFIG,
          callbacks: {
            updateStatus: vi.fn(),
            updateSegments,
            onHistorySaved: vi.fn(),
            onExportComplete: vi.fn(),
            isActiveItem: () => true,
            isCancelRequested: () => cancelled,
            onInstanceIdAssigned: vi.fn(),
          },
        })
      ).rejects.toThrow(/Stream failed|cancelled|no transcript/i);
      expect(commit).not.toHaveBeenCalled();
      expect(item.segments).toEqual(original);
      expect(updateSegments).toHaveBeenLastCalledWith(original);
    }
  );

  it('re-registers embyContext when item has historyId on retry', async () => {
    const item: BatchQueueItem = {
      id: 'queue-emby-retry',
      filename: 'Emby Movie Retry',
      filePath: '/tmp/audio.mp3',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      historyId: 'existing-hist-42',
      embyContext: {
        serverId: 'server-1',
        serverUrl: 'http://localhost:8096',
        itemId: 'movie-42',
        itemName: 'Emby Movie 42',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      },
    };

    const config: AppConfig = { language: 'auto' } as unknown as AppConfig;
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
    };

    await processor.processBatchQueueItem({ item, config, callbacks });

    expect(useEmbyHistoryStore.getState().getContext('existing-hist-42')).toEqual(item.embyContext);
  });

  it('preserves autoExport when item.exportConfig is provided', async () => {
    const item: BatchQueueItem = {
      id: 'queue-export-config',
      filename: 'audio.mp3',
      filePath: '/path/audio.mp3',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: 'proj-1',
      exportConfig: {
        mode: 'translation',
        format: 'srt',
        directory: '/custom/export',
        prefix: '',
      },
      pipelineSnapshot: {
        isProjectPipeline: true,
        enabled: true,
        autoPolish: false,
        autoTranslate: false,
        autoSummary: false,
        autoExport: false,
        exportMode: 'original',
      },
    };

    const config: AppConfig = { language: 'en' } as unknown as AppConfig;
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
    };

    await processor.processBatchQueueItem({ item, config, callbacks });

    expect(mockPorts.pipelineExecutionEngine?.execute).toHaveBeenCalledWith(
      expect.objectContaining({
        exportMode: 'original',
        pipeline: expect.objectContaining({
          autoExport: true,
          exportDirectory: '/custom/export',
          exportFormat: 'srt',
        }),
      })
    );
  });

  it('does not call syncEmbySubtitles when callbacks.isCancelRequested() returns true', async () => {
    const item: BatchQueueItem = {
      id: 'queue-emby-cancel',
      filename: 'Emby Movie Cancelled',
      filePath: '/tmp/audio.mp3',
      status: 'pending',
      progress: 0,
      segments: [{ id: 'seg-1', start: 0, end: 10, text: 'Some text', isFinal: true }],
      projectId: null,
      embyContext: {
        serverId: 'server-1',
        serverUrl: 'http://localhost:8096',
        itemId: 'movie-cancel',
        itemName: 'Emby Movie Cancelled',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      },
    };

    const config: AppConfig = { language: 'auto' } as unknown as AppConfig;
    let cancelRequested = false;
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockImplementation(() => cancelRequested),
      onInstanceIdAssigned: vi.fn(),
    };

    vi.mocked(mockPorts.pipelineExecutionEngine!.execute).mockImplementation(async () => {
      cancelRequested = true;
      return {
        segments: [{ id: 'seg-1', start: 0, end: 10, text: 'Polished text', isFinal: true }],
      };
    });

    vi.mocked(syncEmbySubtitles).mockClear();

    await expect(processor.processBatchQueueItem({ item, config, callbacks })).rejects.toThrow(
      'Task cancelled.'
    );

    expect(syncEmbySubtitles).not.toHaveBeenCalled();
  });

  it('marks errorStage as transcribe when downloadEmbyAudio fails', async () => {
    const item: BatchQueueItem = {
      id: 'batch-emby-dl-fail',
      filename: 'Emby Movie Fail',
      filePath: '',
      sourceType: 'file',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      embyContext: {
        serverId: 'server-1',
        serverUrl: 'http://localhost:8096',
        itemId: 'movie-fail',
        itemName: 'Emby Movie Fail',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      },
    };

    const config: AppConfig = { language: 'auto' } as unknown as AppConfig;
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
    };

    vi.mocked(downloadEmbyAudio).mockRejectedValueOnce(
      new Error('Network timeout downloading audio')
    );

    await expect(processor.processBatchQueueItem({ item, config, callbacks })).rejects.toThrow(
      'Network timeout downloading audio'
    );

    expect(item.errorStage).toBe('transcribe');
  });

  it('removes temp downloaded emby audio and resets item.filePath on transcription error', async () => {
    const item: BatchQueueItem = {
      id: 'batch-emby-dl-err',
      filename: 'Emby Movie Err',
      filePath: '',
      sourceType: 'file',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      embyContext: {
        serverId: 'server-1',
        serverUrl: 'http://localhost:8096',
        itemId: 'movie-err',
        itemName: 'Emby Movie Err',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      },
    };

    const config: AppConfig = { language: 'auto' } as unknown as AppConfig;
    const updateFilePath = vi.fn();
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
      updateFilePath,
    };

    vi.mocked(downloadEmbyAudio).mockResolvedValueOnce('/tmp/downloaded-err-track.mp3');
    vi.mocked(mockPorts.transcriptionService.transcribeFile).mockRejectedValueOnce(
      new Error('Transcribe failed')
    );
    vi.mocked(remove).mockClear();

    await expect(processor.processBatchQueueItem({ item, config, callbacks })).rejects.toThrow(
      'Transcribe failed'
    );

    expect(item.filePath).toBe('');
    expect(updateFilePath).toHaveBeenCalledWith('');
    expect(remove).toHaveBeenCalledWith('/tmp/downloaded-err-track.mp3');
  });
  it('passes local item.filePath and non-stream flag to saveImportedFile when item has embyContext', async () => {
    const item: BatchQueueItem = {
      id: 'batch-emby-save-history',
      filename: 'Emby Movie History',
      filePath: '',
      sourceType: 'file',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      embyContext: {
        serverId: 'server-1',
        serverUrl: 'http://localhost:8096',
        itemId: 'movie-hist',
        itemName: 'Emby Movie History',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      },
    };

    const config: AppConfig = { language: 'auto' } as unknown as AppConfig;
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
      updateFilePath: vi.fn(),
    };

    vi.mocked(downloadEmbyAudio).mockResolvedValueOnce('/tmp/downloaded-emby-history.mp3');
    vi.mocked(mockPorts.transcriptionService.transcribeFile).mockResolvedValueOnce([
      { id: 'seg-1', start: 0, end: 5, text: 'Hello world', isFinal: true },
    ]);
    vi.mocked(mockPorts.historyService.saveImportedFileToProject).mockClear();

    await processor.processBatchQueueItem({ item, config, callbacks });

    expect(mockPorts.historyService.saveImportedFileToProject).toHaveBeenCalledWith(
      '/tmp/downloaded-emby-history.mp3',
      expect.any(Array),
      5,
      undefined,
      null,
      'batch-emby-save-history',
      { mode: 'managed', token: 'audio-token' }
    );
  });
  it('performs concurrent streaming translation during transcribeFile and reconciles translations onto final segments', async () => {
    const mockTranslate = vi
      .fn()
      .mockImplementation(async (_cfg, segs: Array<{ id: string; text: string }>) => {
        return segs.map((s) => ({ id: s.id, translation: `Translated: ${s.text}` }));
      });
    mockPorts.translationService = {
      translateSegmentsWithConfig: mockTranslate,
    } as unknown as BatchItemProcessorPorts['translationService'];

    const emittedSegments = Array.from({ length: 12 }, (_, i) => ({
      id: `seg-${i + 1}`,
      start: i,
      end: i + 1,
      text: `Hello ${i + 1}`,
      isFinal: true,
    }));

    vi.mocked(mockPorts.transcriptionService.transcribeFile).mockImplementationOnce(
      async (_src, _onProgress, onSegment) => {
        for (const seg of emittedSegments) {
          onSegment?.(seg);
        }
        return emittedSegments;
      }
    );

    const item: BatchQueueItem = {
      id: 'queue-concurrent-1',
      filename: 'video.mp4',
      filePath: '/path/video.mp4',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      pipelineSnapshot: {
        isProjectPipeline: false,
        enabled: true,
        autoPolish: false,
        autoTranslate: true,
        targetLanguage: 'zh-CN',
        autoSummary: false,
        autoExport: false,
      },
    };

    const config: AppConfig = {
      language: 'auto',
      translationLanguage: 'zh-CN',
    } as unknown as AppConfig;

    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
      updateFilePath: vi.fn(),
    };

    await processor.processBatchQueueItem({ item, config, callbacks });

    expect(mockTranslate).toHaveBeenCalled();
    expect(mockPorts.pipelineExecutionEngine?.execute).toHaveBeenCalledWith(
      expect.objectContaining({
        segments: expect.arrayContaining([
          expect.objectContaining({ id: 'seg-1', translation: 'Translated: Hello 1' }),
          expect.objectContaining({ id: 'seg-12', translation: 'Translated: Hello 12' }),
        ]),
      })
    );
  });

  it.each(['project', 'manual', 'jellyfin'] as const)(
    'publishes %s translations before ASR finishes and passes final pipeline results on',
    async (entry) => {
      const settings = addLlmModel(undefined, { provider: 'local', model: 'test.gguf' });
      const polish = vi.fn(async (_config: AppConfig, segments: TranscriptSegment[]) =>
        segments.map(({ id, text }) => ({ id, text: `Polished ${text}` }))
      );
      mockPorts.polishService.polishSegmentsWithConfig = polish;
      const previewReady = Promise.withResolvers<void>();
      const emit = Promise.withResolvers<(segment: TranscriptSegment) => void>();
      const finishAsr = Promise.withResolvers<TranscriptSegment[]>();
      const translatedSegments = Array.from({ length: 6 }, (_, index) => ({
        id: `seg-${index}`,
        start: index,
        end: index + 1,
        text: `Raw ${index}`,
        isFinal: true,
      }));
      const [first, ...rest] = translatedSegments;
      const final = [{ ...first, text: 'Polished', translation: 'Final translation' }];
      vi.mocked(mockPorts.transcriptionService.transcribeFile).mockImplementationOnce(
        async (_src, _onProgress, onSegment) => {
          if (!onSegment) throw new Error('Missing ASR event callback');
          emit.resolve(onSegment);
          onSegment(first);
          return finishAsr.promise;
        }
      );
      vi.mocked(mockPorts.translationService.translateSegmentsWithConfig).mockImplementation(
        async (_config, segments) => segments.map(({ id }) => ({ id, translation: 'Preview' }))
      );
      vi.mocked(mockPorts.pipelineExecutionEngine?.execute)?.mockResolvedValue({ segments: final });
      const commitSystemTranscriptUpdate = vi.fn().mockResolvedValue(undefined);
      vi.mocked(mockPorts.useHistoryStore.getState).mockReturnValue({
        ...mockPorts.useHistoryStore.getState(),
        commitSystemTranscriptUpdate,
      });
      const item: BatchQueueItem = {
        id: `queue-realtime-${entry}`,
        filename: 'video.mp4',
        filePath: '/path/video.mp4',
        status: 'pending',
        progress: 0,
        segments: [],
        historyId: entry === 'project' ? 'existing-history' : undefined,
        projectId: entry === 'project' ? 'proj-1' : null,
        pipelineSnapshot: {
          isProjectPipeline: entry === 'project',
          enabled: true,
          autoPolish: true,
          autoTranslate: entry === 'project',
          targetLanguage: 'fr',
          autoSummary: false,
          autoExport: false,
        },
        mediaServerContext:
          entry === 'jellyfin'
            ? {
                serverId: 'jellyfin',
                serverType: 'jellyfin',
                serverUrl: 'http://localhost:8096',
                itemId: 'video',
                itemName: 'Video',
                audioStreamIndex: 0,
                subtitleMode: 'bilingual',
                targetLanguage: 'ja',
              }
            : undefined,
      };
      const callbacks = {
        updateStatus: vi.fn(),
        updateSegments: vi.fn((segments: TranscriptSegment[]) => {
          if (segments.some((segment) => segment.translation === 'Preview')) previewReady.resolve();
        }),
        onHistorySaved: vi.fn(),
        onExportComplete: vi.fn(),
        isActiveItem: () => false,
        isCancelRequested: () => false,
        onInstanceIdAssigned: vi.fn(),
      };

      const processing = processor.processBatchQueueItem({
        item,
        config: {
          ...DEFAULT_CONFIG,
          llmSettings: setFeatureModelSelection(settings, 'polish', settings.modelOrder[0]),
        },
        callbacks,
      });
      const onSegment = await emit.promise;
      if (entry === 'manual') {
        expect(updateBatchTranslation(item.id, 'de', 'en', true)).toBe(true);
      }
      if (entry === 'jellyfin') {
        expect(updateBatchTranslation(item.id, 'fr', 'en')).toBe(true);
      }
      for (const segment of rest) onSegment(segment);
      try {
        await previewReady.promise;
        expect(mockPorts.pipelineExecutionEngine?.execute).not.toHaveBeenCalled();
        if (entry === 'project') {
          await vi.waitFor(() => {
            expect(commitSystemTranscriptUpdate).toHaveBeenCalledWith(
              'existing-history',
              expect.arrayContaining([expect.objectContaining({ translation: 'Preview' })])
            );
          });
        } else {
          expect(commitSystemTranscriptUpdate).not.toHaveBeenCalled();
          expect(callbacks.onHistorySaved).not.toHaveBeenCalled();
        }
      } finally {
        finishAsr.resolve(translatedSegments);
        await processing;
      }

      expect(polish).toHaveBeenCalledTimes(2);
      expect(
        vi
          .mocked(mockPorts.translationService.translateSegmentsWithConfig)
          .mock.calls.flatMap((call) => call[1].map((segment) => segment.text))
      ).toEqual(translatedSegments.map((segment) => `Polished ${segment.text}`));
      expect(mockPorts.pipelineExecutionEngine?.execute).toHaveBeenCalledWith(
        expect.objectContaining({
          streamingProcessed: true,
          pipeline: expect.objectContaining({
            autoPolish: true,
            autoTranslate: true,
            targetLanguage: { project: 'fr', manual: 'de', jellyfin: 'fr' }[entry],
          }),
          segments: expect.arrayContaining([expect.objectContaining({ translation: 'Preview' })]),
        })
      );
      expect(callbacks.updateSegments).toHaveBeenLastCalledWith(final);
      if (entry === 'jellyfin') {
        expect(syncEmbySubtitles).toHaveBeenLastCalledWith(
          final,
          expect.objectContaining({ serverType: 'jellyfin', targetLanguage: 'fr' }),
          expect.anything()
        );
      }
      expect(updateBatchTranslation(item.id, 'de', 'en', true)).toBe(false);
    }
  );

  it('serializes and coalesces incremental history commits while a write is blocked', async () => {
    let activeCommits = 0;
    let maximumConcurrentCommits = 0;
    const commitGates: Array<() => void> = [];
    const commitSystemTranscriptUpdate = vi.fn(
      (_historyId: string, _segments: TranscriptSegment[]) =>
        new Promise<HistoryItem>((resolve) => {
          activeCommits += 1;
          maximumConcurrentCommits = Math.max(maximumConcurrentCommits, activeCommits);
          commitGates.push(() => {
            activeCommits -= 1;
            resolve({
              id: 'existing-history',
              timestamp: 0,
              duration: 0,
              audioPath: '',
              transcriptPath: '',
              title: '',
              previewText: '',
            });
          });
        })
    );
    vi.mocked(mockPorts.useHistoryStore.getState).mockReturnValue({
      ...mockPorts.useHistoryStore.getState(),
      commitSystemTranscriptUpdate,
    });
    vi.mocked(mockPorts.translationService.translateSegmentsWithConfig).mockImplementation(
      async (_config, segments) =>
        segments.map(({ id, text }) => ({ id, translation: `Translated: ${text}` }))
    );
    vi.mocked(mockPorts.pipelineExecutionEngine!.execute).mockImplementation(
      async ({ segments }) => ({ segments })
    );

    const segments = Array.from({ length: 60 }, (_, index) => ({
      id: `seg-${index}`,
      start: index,
      end: index + 1,
      text: `Line ${index}`,
      isFinal: true,
    }));
    vi.mocked(mockPorts.transcriptionService.transcribeFile).mockImplementationOnce(
      async (_source, _onProgress, onSegment) => {
        for (const segment of segments) onSegment?.(segment);
        return segments;
      }
    );
    const item: BatchQueueItem = {
      id: 'queue-history-commit-order',
      filename: 'audio.wav',
      filePath: '/audio.wav',
      status: 'pending',
      progress: 0,
      segments: [],
      historyId: 'existing-history',
      projectId: null,
      pipelineSnapshot: {
        isProjectPipeline: false,
        enabled: true,
        autoPolish: false,
        autoTranslate: true,
        targetLanguage: 'zh',
        autoSummary: false,
        autoExport: false,
      },
    };
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(false),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
    };

    const processing = processor.processBatchQueueItem({ item, config: DEFAULT_CONFIG, callbacks });
    await vi.waitFor(() => expect(commitSystemTranscriptUpdate).toHaveBeenCalledTimes(1));
    expect(maximumConcurrentCommits).toBe(1);
    commitGates[0]();

    await vi.waitFor(() => expect(commitSystemTranscriptUpdate).toHaveBeenCalledTimes(2));
    expect(maximumConcurrentCommits).toBe(1);
    commitGates[1]();

    await processing;
    expect(commitSystemTranscriptUpdate).toHaveBeenCalledTimes(2);
    expect(commitSystemTranscriptUpdate.mock.calls[1][1].filter((s) => s.translation)).toHaveLength(
      60
    );

    expect(maximumConcurrentCommits).toBe(1);
    expect(mockPorts.pipelineExecutionEngine!.execute).toHaveBeenCalledWith(
      expect.objectContaining({
        segments: expect.arrayContaining([
          expect.objectContaining({ id: 'seg-0', translation: 'Translated: Line 0' }),
          expect.objectContaining({ id: 'seg-59', translation: 'Translated: Line 59' }),
        ]),
      })
    );
  });

  it('does not push non-final intermediate segments to streaming translation scheduler until finalized', async () => {
    const translatedTexts: string[] = [];
    const mockTranslate = vi
      .fn()
      .mockImplementation(async (_cfg, segs: Array<{ id: string; text: string }>) => {
        for (const s of segs) {
          translatedTexts.push(s.text);
        }
        return segs.map((s) => ({ id: s.id, translation: `Translated: ${s.text}` }));
      });
    mockPorts.translationService = {
      translateSegmentsWithConfig: mockTranslate,
    } as unknown as BatchItemProcessorPorts['translationService'];

    vi.mocked(mockPorts.transcriptionService.transcribeFile).mockImplementationOnce(
      async (_src, _onProgress, onSegment) => {
        // Emit non-final draft
        onSegment?.({
          id: 'seg-1',
          start: 0,
          end: 1,
          text: 'Hel...',
          isFinal: false,
        });
        // Emit final segment
        onSegment?.({
          id: 'seg-1',
          start: 0,
          end: 2,
          text: 'Hello world',
          isFinal: true,
        });
        return [{ id: 'seg-1', start: 0, end: 2, text: 'Hello world', isFinal: true }];
      }
    );

    const item: BatchQueueItem = {
      id: 'queue-nonfinal-1',
      filename: 'audio.wav',
      filePath: '/path/audio.wav',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      pipelineSnapshot: {
        isProjectPipeline: false,
        enabled: true,
        autoPolish: false,
        autoTranslate: true,
        targetLanguage: 'zh-CN',
        autoSummary: false,
        autoExport: false,
      },
    };

    const config: AppConfig = {
      language: 'auto',
      translationLanguage: 'zh-CN',
    } as unknown as AppConfig;

    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: vi.fn().mockReturnValue(true),
      isCancelRequested: vi.fn().mockReturnValue(false),
      onInstanceIdAssigned: vi.fn(),
      updateFilePath: vi.fn(),
    };

    await processor.processBatchQueueItem({ item, config, callbacks });

    // Verify draft was not translated; only final text was translated
    expect(translatedTexts).not.toContain('Hel...');
    expect(translatedTexts).toContain('Hello world');
    expect(mockPorts.pipelineExecutionEngine?.execute).toHaveBeenCalledWith(
      expect.objectContaining({
        segments: [
          expect.objectContaining({
            id: 'seg-1',
            text: 'Hello world',
            translation: 'Translated: Hello world',
          }),
        ],
      })
    );
  });

  it.each([false, true])(
    'drains once on graceful URL stream stop (autoPolish=%s)',
    async (autoPolish) => {
      const settings = addLlmModel(undefined, { provider: 'local', model: 'test.gguf' });
      const polish = vi.fn(async (_cfg, batch: TranscriptSegment[]) =>
        batch.map(({ id, text }) => ({ id, text: `P:${text}` }))
      );
      mockPorts.polishService.polishSegmentsWithConfig = polish;
      const mockTranslate = vi
        .fn()
        .mockImplementation(async (_cfg, segs: Array<{ id: string; text: string }>) => {
          return segs.map((s) => ({ id: s.id, translation: `Translated: ${s.text}` }));
        });
      mockPorts.translationService = {
        translateSegmentsWithConfig: mockTranslate,
      } as unknown as BatchItemProcessorPorts['translationService'];

      vi.mocked(mockPorts.transcriptionService.transcribeFile).mockImplementationOnce(
        async (_src, _onProgress, onSegment) => {
          onSegment?.({
            id: 'seg-stream-1',
            start: 0,
            end: 3,
            text: 'Stream chunk 1',
            isFinal: true,
          });
          await Promise.resolve();
          // Graceful stream stop terminates with Task cancelled error
          throw new Error('Task cancelled.');
        }
      );

      const item: BatchQueueItem = {
        id: 'queue-stream-translate',
        filename: 'live.m3u8',
        filePath: 'https://example.com/live.m3u8',
        sourceType: 'url_stream',
        status: 'pending',
        progress: 0,
        segments: [],
        projectId: null,
        pipelineSnapshot: {
          isProjectPipeline: false,
          enabled: true,
          autoPolish,
          autoPolishFrequency: 1,
          autoTranslate: true,
          targetLanguage: 'zh-CN',
          autoSummary: false,
          autoExport: false,
        },
      };

      const config: AppConfig = {
        ...DEFAULT_CONFIG,
        llmSettings: setFeatureModelSelection(settings, 'polish', settings.modelOrder[0]),
        language: 'auto',
        translationLanguage: 'zh-CN',
      } as unknown as AppConfig;

      const callbacks = {
        updateStatus: vi.fn(),
        updateSegments: vi.fn(),
        onHistorySaved: vi.fn(),
        onExportComplete: vi.fn(),
        isActiveItem: vi.fn().mockReturnValue(true),
        isCancelRequested: vi.fn().mockReturnValue(false),
        onInstanceIdAssigned: vi.fn(),
        updateFilePath: vi.fn(),
      };

      await expect(
        processor.processBatchQueueItem({ item, config, callbacks })
      ).resolves.toBeUndefined();

      expect(polish).toHaveBeenCalledTimes(autoPolish ? 1 : 0);
      expect(mockTranslate).toHaveBeenCalledTimes(1);
      expect(mockPorts.pipelineExecutionEngine?.execute).toHaveBeenCalledWith(
        expect.objectContaining({
          segments: [
            expect.objectContaining({
              id: 'seg-stream-1',
              translation: autoPolish
                ? 'Translated: P:Stream chunk 1'
                : 'Translated: Stream chunk 1',
            }),
          ],
        })
      );
    }
  );
  it.each(['allocation', 'missing artifact', 'commit'])(
    'keeps text and reports an audio %s failure',
    async (failure) => {
      const item: BatchQueueItem = {
        id: 'audio-failure',
        filename: 'movie.mkv',
        filePath: '/media/movie.mkv',
        status: 'pending',
        progress: 0,
        segments: [],
        projectId: null,
      };
      if (failure === 'allocation') {
        vi.mocked(mockPorts.historyService.prepareAudio).mockRejectedValue(new Error('Disk full'));
      }
      vi.mocked(mockPorts.historyService.saveImportedFileToProject).mockResolvedValue({
        id: 'hist-1',
        title: 'Movie',
        duration: 10,
        audioStatus: 'missing',
      } as HistoryItem);
      if (failure === 'commit') {
        vi.mocked(mockPorts.historyService.saveImportedFileToProject).mockRejectedValueOnce(
          new Error('Audio commit failed')
        );
      }
      const callbacks = {
        updateStatus: vi.fn(),
        updateSegments: vi.fn(),
        onHistorySaved: vi.fn(),
        onExportComplete: vi.fn(),
        isActiveItem: () => true,
        isCancelRequested: () => false,
        onInstanceIdAssigned: vi.fn(),
        updateAudioSaveError: vi.fn(),
      };
      await processor.processBatchQueueItem({ item, config: DEFAULT_CONFIG, callbacks });
      expect(mockPorts.historyService.saveImportedFileToProject).toHaveBeenCalledWith(
        item.filePath,
        expect.any(Array),
        10,
        undefined,
        null,
        item.id,
        failure === 'allocation' ? { mode: 'missing' } : { mode: 'managed', token: 'audio-token' }
      );
      expect(callbacks.onHistorySaved).toHaveBeenCalledWith(
        expect.objectContaining({ audioStatus: 'missing' })
      );
      expect(item.audioSaveError).toBeTruthy();
      expect(callbacks.updateAudioSaveError).toHaveBeenLastCalledWith(item.audioSaveError);
      expect(mockPorts.pipelineExecutionEngine?.execute).toHaveBeenCalled();
      if (failure === 'commit') {
        expect(mockPorts.historyService.saveImportedFileToProject).toHaveBeenLastCalledWith(
          item.filePath,
          expect.any(Array),
          10,
          undefined,
          null,
          item.id,
          { mode: 'missing' }
        );
        expect(item.audioSaveError).toBe('Audio commit failed');
      }
    }
  );

  it('saves URL text with retention disabled and allocates no audio task', async () => {
    const item: BatchQueueItem = {
      id: 'url-text',
      filename: 'Podcast',
      filePath: 'https://example.com/media.mp3',
      sourceType: 'url_stream',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
    };
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: () => true,
      isCancelRequested: () => false,
      onInstanceIdAssigned: vi.fn(),
    };
    await processor.processBatchQueueItem({ item, config: DEFAULT_CONFIG, callbacks });
    expect(mockPorts.historyService.prepareAudio).not.toHaveBeenCalled();
    expect(mockPorts.historyService.discardAudio).not.toHaveBeenCalled();
    expect(mockPorts.transcriptionService.transcribeFile).toHaveBeenCalledWith(
      item.filePath,
      expect.any(Function),
      expect.any(Function),
      undefined,
      undefined,
      DEFAULT_CONFIG,
      expect.any(Function),
      null,
      expect.any(Function)
    );
    expect(mockPorts.historyService.saveImportedFileToProject).toHaveBeenCalledWith(
      item.filePath,
      expect.any(Array),
      10,
      undefined,
      null,
      item.id,
      { mode: 'textOnly' }
    );
  });

  it('waits for transcription and writer closure before discarding a cancelled audio task', async () => {
    const item: BatchQueueItem = {
      id: 'cancel-audio',
      filename: 'movie.mkv',
      filePath: '/media/movie.mkv',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
    };
    let cancelRequested = false;
    let closeWriter!: () => void;
    const stopped = new Promise<void>((resolve) => {
      closeWriter = resolve;
    });
    const events: string[] = [];
    vi.mocked(mockPorts.transcriptionService.transcribeFile).mockImplementation(async () => {
      await stopped;
      events.push('writer closed');
      throw new Error('Task cancelled.');
    });
    vi.mocked(mockPorts.historyService.discardAudio).mockImplementation(async () => {
      events.push('discarded');
    });
    const callbacks = {
      updateStatus: vi.fn(),
      updateSegments: vi.fn(),
      onHistorySaved: vi.fn(),
      onExportComplete: vi.fn(),
      isActiveItem: () => true,
      isCancelRequested: () => cancelRequested,
      onInstanceIdAssigned: vi.fn(),
    };
    const processing = processor.processBatchQueueItem({ item, config: DEFAULT_CONFIG, callbacks });
    await vi.waitFor(() =>
      expect(mockPorts.transcriptionService.transcribeFile).toHaveBeenCalled()
    );
    cancelRequested = true;
    expect(mockPorts.historyService.discardAudio).not.toHaveBeenCalled();
    closeWriter();
    await expect(processing).rejects.toThrow('Task cancelled.');
    expect(events).toEqual(['writer closed', 'discarded']);
  });

  it.each([
    ['今天我们开会。', '开会，讨论下季度预算', '讨论下季度预算', 9],
    ['Before disconnect.', 'Disconnect, and after', 'and after', 9],
    ['Start', 'artistic direction', 'artistic direction', 9],
    ['The art', 'artistic direction', 'artistic direction', 9],
    ['我们开会', '开会讨论', '开会讨论', 10],
  ] as const)('merges resumed text across %s / %s', (previous, text, expected, start) => {
    const result = mergeResumedSegments(
      [{ id: '1', start: 0, end: 10, text: previous, isFinal: true }],
      [{ id: '2', start, end: 15, text, isFinal: true, translation: 'old' }]
    );
    expect(result[1].text).toBe(expected);
    if (text !== expected) {
      expect(result[1].start).toBe(10);
      expect(result[1].translation).toBeUndefined();
      expect(result[1].timing?.units.map((u) => u.text).join('')).toBe(expected);
    } else expect(result[1].start).toBe(start);
  });

  it('keeps timing for only the surviving tokens after a resume', () => {
    const result = mergeResumedSegments(
      [{ id: 'before', text: '今天开会', start: 0, end: 10, isFinal: true }],
      [
        {
          id: 'after',
          text: '开会讨论',
          start: 9,
          end: 12,
          isFinal: true,
          tokens: ['开会', '讨论'],
          timestamps: [9, 10],
          durations: [1, 2],
        },
        { id: 'same-leg', text: '讨论预算', start: 11, end: 17, isFinal: true },
      ]
    );
    expect(result[1]).toMatchObject({
      start: 10,
      end: 12,
      text: '讨论',
      tokens: ['讨论'],
      timestamps: [10],
      durations: [2],
    });
    expect(result[2].text).toBe('讨论预算');
  });

  it.each(['alignment', 'diarization', 'missing models'])(
    'checks local file requirements for %s',
    async (feature) => {
      const resolve = vi.fn().mockResolvedValue({
        kind: 'audioFile',
        sourceMode: 'audio_stream',
        path: '/tmp/resolved.mp3',
      });
      vi.mocked(mockPorts.asrConfigService.resolveAsrTranscriptionRequest).mockReturnValue({
        engine: 'local',
        mode: 'batch',
        modelPath: '/models/whisper',
        alignmentModel: feature === 'alignment' ? '/models/align' : null,
      } as AsrTranscriptionRequest);
      const item: BatchQueueItem = {
        id: 'local',
        filename: 'Movie',
        filePath: '',
        sourceType: 'url_stream',
        status: 'pending',
        progress: 0,
        segments: [],
        projectId: null,
        mediaServerContext: {
          serverId: 'srv',
          serverType: 'emby',
          serverUrl: 'http://emby.local',
          itemId: 'item',
          itemName: 'Movie',
          audioStreamIndex: 1,
          subtitleMode: 'bilingual',
          targetLanguage: 'zh-CN',
          expectedDurationSeconds: 3600,
        },
      };
      await new BatchItemProcessor({
        ...mockPorts,
        resolveMediaServerAudioSource: resolve,
      }).processBatchQueueItem({
        item,
        config: {
          ...DEFAULT_CONFIG,
          batchSpeakerDiarizationEnabled: feature !== 'alignment',
          batchSpeakerSegmentationModelPath:
            feature === 'diarization' ? '/models/segmentation' : '',
          batchSpeakerEmbeddingModelPath: '/models/embedding',
        },
        callbacks: {
          updateStatus: vi.fn(),
          updateSegments: vi.fn(),
          onHistorySaved: vi.fn(),
          onExportComplete: vi.fn(),
          isActiveItem: () => true,
          isCancelRequested: () => false,
          onInstanceIdAssigned: vi.fn(),
        },
      });
      expect(resolve).toHaveBeenCalledWith(
        expect.objectContaining({
          purpose: 'initial',
          expectedDurationSeconds: 3600,
          needsFileProcessing: feature !== 'missing models',
        })
      );
    }
  );

  it('uses resolved 302 direct stream options without persisting ephemeral CDN URL to history', async () => {
    const resolveMock = vi.fn().mockResolvedValue({
      kind: 'directStream',
      url: 'https://cdn.cloud.example/signed?token=ephemeral123',
      audioStreamOrdinal: 1,
      userAgent: 'Sona-Desktop/1.0',
      redirected: true,
      allowAudioFallback: true,
    });
    const localProcessor = new BatchItemProcessor({
      ...mockPorts,
      asrConfigService: {
        resolveAsrTranscriptionRequest: vi.fn().mockReturnValue({
          engine: 'local',
          mode: 'batch',
          modelPath: '/models/whisper',
        }),
        isAsrRequestConfigured: vi.fn().mockReturnValue(true),
      } as unknown as BatchItemProcessorPorts['asrConfigService'],
      downloadMediaServerAudio: vi.fn(),
      resolveMediaServerAudioSource: resolveMock,
    });
    const item: BatchQueueItem = {
      id: 'item-302',
      filename: 'Episode 01',
      filePath: '',
      sourceType: 'url_stream',
      streamUrl: 'http://emby.local:8096/Videos/ep1/stream.mkv?Static=true',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      mediaServerContext: {
        serverId: 'srv-302',
        serverType: 'emby',
        serverUrl: 'http://emby.local:8096',
        itemId: 'ep1',
        itemName: 'Episode 01',
        audioStreamIndex: 2,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
        mediaSourceId: 'ms-1',
        container: 'mkv',
      },
    };
    await localProcessor.processBatchQueueItem({
      item,
      config: { ...DEFAULT_CONFIG, ffmpegEnabled: true },
      callbacks: {
        updateStatus: vi.fn(),
        updateSegments: vi.fn(),
        onHistorySaved: vi.fn(),
        onExportComplete: vi.fn(),
        isActiveItem: () => true,
        isCancelRequested: () => false,
        onInstanceIdAssigned: vi.fn(),
      },
    });
    expect(resolveMock).toHaveBeenCalledWith(
      expect.objectContaining({
        serverId: 'srv-302',
        itemId: 'ep1',
        streamIndex: 2,
        ffmpegEnabled: true,
        forOnlineAsr: false,
      })
    );
    expect(mockPorts.transcriptionService.transcribeFile).toHaveBeenCalledWith(
      'https://cdn.cloud.example/signed?token=ephemeral123',
      expect.any(Function),
      expect.any(Function),
      undefined,
      undefined,
      expect.any(Object),
      expect.any(Function),
      null,
      expect.any(Function),
      {
        streamInputOptions: {
          audioStreamIndex: 1,
          userAgent: 'Sona-Desktop/1.0',
        },
      }
    );
    expect(mockPorts.historyService.saveImportedFileToProject).toHaveBeenCalledWith(
      'http://emby.local:8096/Videos/ep1/stream.mkv?Static=true',
      expect.any(Array),
      expect.any(Number),
      undefined,
      null,
      'item-302',
      expect.any(Object)
    );
  });

  it('auto-falls back to audio stream once when direct stream transcription fails', async () => {
    const resolveMock = vi.fn().mockResolvedValueOnce({
      kind: 'directStream',
      url: 'https://cdn.cloud.example/expired',
      audioStreamOrdinal: 0,
      userAgent: 'Sona-Desktop/1.0',
      redirected: true,
      allowAudioFallback: true,
    });
    const dlMock = vi.fn();
    resolveMock.mockResolvedValueOnce({
      kind: 'audioFile',
      path: '/tmp/fallback_audio.mp3',
      sourceMode: 'audio_stream',
    });
    vi.mocked(mockPorts.transcriptionService.transcribeFile)
      .mockRejectedValueOnce(new Error('HTTP 403 Forbidden'))
      .mockResolvedValueOnce([
        { id: 'seg-fb', start: 0, end: 3, text: 'Recovered', isFinal: true },
      ]);
    const localProcessor = new BatchItemProcessor({
      ...mockPorts,
      downloadMediaServerAudio: dlMock,
      resolveMediaServerAudioSource: resolveMock,
    });
    const item: BatchQueueItem = {
      id: 'item-302-fb',
      filename: 'Episode 02',
      filePath: '',
      sourceType: 'url_stream',
      streamUrl: 'http://emby.local:8096/Videos/ep2/stream.mkv?Static=true',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      mediaServerContext: {
        serverId: 'srv-302',
        serverType: 'emby',
        serverUrl: 'http://emby.local:8096',
        itemId: 'ep2',
        itemName: 'Episode 02',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      },
    };
    await localProcessor.processBatchQueueItem({
      item,
      config: { ...DEFAULT_CONFIG, ffmpegEnabled: true },
      callbacks: {
        updateStatus: vi.fn(),
        updateSegments: vi.fn(),
        onHistorySaved: vi.fn(),
        onExportComplete: vi.fn(),
        isActiveItem: () => true,
        isCancelRequested: () => false,
        onInstanceIdAssigned: vi.fn(),
      },
    });
    expect(dlMock).not.toHaveBeenCalled();
    expect(resolveMock).toHaveBeenNthCalledWith(
      2,
      expect.objectContaining({
        purpose: 'fallbackAudio',
        instanceId: expect.stringMatching(/^media-resolve-/),
      })
    );
    expect(mockPorts.transcriptionService.transcribeFile).toHaveBeenCalledTimes(2);
    expect(vi.mocked(mockPorts.transcriptionService.transcribeFile).mock.calls[1]?.[0]).toBe(
      '/tmp/fallback_audio.mp3'
    );
  });

  it('does not fall back to audio stream when allowAudioFallback is false', async () => {
    const resolveMock = vi.fn().mockResolvedValue({
      kind: 'directStream',
      url: 'https://cdn.cloud.example/forbidden',
      audioStreamOrdinal: 0,
      userAgent: 'Sona-Desktop/1.0',
      redirected: true,
      allowAudioFallback: false,
    });
    const dlMock = vi.fn();
    vi.mocked(mockPorts.transcriptionService.transcribeFile).mockRejectedValueOnce(
      new Error('HTTP 403 Forbidden')
    );
    const localProcessor = new BatchItemProcessor({
      ...mockPorts,
      downloadMediaServerAudio: dlMock,
      resolveMediaServerAudioSource: resolveMock,
    });
    const item: BatchQueueItem = {
      id: 'item-302-nofb',
      filename: 'Episode 03',
      filePath: '',
      sourceType: 'url_stream',
      streamUrl: 'http://emby.local:8096/Videos/ep3/stream.mkv?Static=true',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      mediaServerContext: {
        serverId: 'srv-302',
        serverType: 'emby',
        serverUrl: 'http://emby.local:8096',
        itemId: 'ep3',
        itemName: 'Episode 03',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      },
    };
    await expect(
      localProcessor.processBatchQueueItem({
        item,
        config: { ...DEFAULT_CONFIG, ffmpegEnabled: true },
        callbacks: {
          updateStatus: vi.fn(),
          updateSegments: vi.fn(),
          onHistorySaved: vi.fn(),
          onExportComplete: vi.fn(),
          isActiveItem: () => true,
          isCancelRequested: () => false,
          onInstanceIdAssigned: vi.fn(),
        },
      })
    ).rejects.toThrow('HTTP 403 Forbidden');
    expect(dlMock).not.toHaveBeenCalled();
  });

  it('aborts runtime fallback if cancelled during fallback audio download', async () => {
    const resolveMock = vi.fn().mockResolvedValueOnce({
      kind: 'directStream',
      url: 'https://cdn.cloud.example/expired',
      audioStreamOrdinal: 0,
      userAgent: 'Sona-Desktop/1.0',
      redirected: true,
      allowAudioFallback: true,
    });
    let cancelled = false;
    const dlMock = vi.fn();
    resolveMock.mockImplementationOnce(async () => {
      cancelled = true;
      return { kind: 'audioFile', path: '/tmp/fallback_audio.mp3', sourceMode: 'audio_stream' };
    });
    vi.mocked(mockPorts.transcriptionService.transcribeFile).mockRejectedValueOnce(
      new Error('HTTP 403 Forbidden')
    );
    const localProcessor = new BatchItemProcessor({
      ...mockPorts,
      downloadMediaServerAudio: dlMock,
      resolveMediaServerAudioSource: resolveMock,
    });
    const item: BatchQueueItem = {
      id: 'item-302-cancel-fb',
      filename: 'Episode 04',
      filePath: '',
      sourceType: 'url_stream',
      streamUrl: 'http://emby.local:8096/Videos/ep4/stream.mkv?Static=true',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      mediaServerContext: {
        serverId: 'srv-302',
        serverType: 'emby',
        serverUrl: 'http://emby.local:8096',
        itemId: 'ep4',
        itemName: 'Episode 04',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      },
    };
    await expect(
      localProcessor.processBatchQueueItem({
        item,
        config: { ...DEFAULT_CONFIG, ffmpegEnabled: true },
        callbacks: {
          updateStatus: vi.fn(),
          updateSegments: vi.fn(),
          onHistorySaved: vi.fn(),
          onExportComplete: vi.fn(),
          isActiveItem: () => true,
          isCancelRequested: () => cancelled,
          onInstanceIdAssigned: vi.fn(),
        },
      })
    ).rejects.toThrow(/cancel/i);
    expect(dlMock).not.toHaveBeenCalled();
    expect(resolveMock).toHaveBeenNthCalledWith(
      2,
      expect.objectContaining({
        purpose: 'fallbackAudio',
        instanceId: expect.stringMatching(/^media-resolve-/),
      })
    );
    expect(mockPorts.transcriptionService.transcribeFile).toHaveBeenCalledTimes(1);
  });

  it('clears partial segments from scheduler/UI before retrying fallback audio download', async () => {
    const resolveMock = vi.fn().mockResolvedValueOnce({
      kind: 'directStream',
      url: 'https://cdn.cloud.example/partial',
      audioStreamOrdinal: 0,
      userAgent: 'Sona-Desktop/1.0',
      redirected: true,
      allowAudioFallback: true,
    });
    const dlMock = vi.fn();
    resolveMock.mockResolvedValueOnce({
      kind: 'audioFile',
      path: '/tmp/recovered_audio.mp3',
      sourceMode: 'audio_stream',
    });
    const updateSegments = vi.fn();
    const onInstanceIdAssigned = vi.fn();
    vi.mocked(mockPorts.transcriptionService.transcribeFile)
      .mockImplementationOnce(async (_src, _onProg, onSeg) => {
        onSeg?.({ id: 'stale-1', start: 0, end: 2, text: 'Partial stale', isFinal: true });
        throw new Error('Stream dropped');
      })
      .mockResolvedValueOnce([{ id: 'fresh-1', start: 0, end: 4, text: 'Fresh', isFinal: true }]);
    const localProcessor = new BatchItemProcessor({
      ...mockPorts,
      downloadMediaServerAudio: dlMock,
      resolveMediaServerAudioSource: resolveMock,
    });
    const item: BatchQueueItem = {
      id: 'item-302-clear',
      filename: 'Episode 05',
      filePath: '',
      sourceType: 'url_stream',
      streamUrl: 'http://emby.local:8096/Videos/ep5/stream.mkv?Static=true',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      mediaServerContext: {
        serverId: 'srv-302',
        serverType: 'emby',
        serverUrl: 'http://emby.local:8096',
        itemId: 'ep5',
        itemName: 'Episode 05',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      },
    };
    await localProcessor.processBatchQueueItem({
      item,
      config: { ...DEFAULT_CONFIG, ffmpegEnabled: true },
      callbacks: {
        updateStatus: vi.fn(),
        updateSegments,
        onHistorySaved: vi.fn(),
        onExportComplete: vi.fn(),
        isActiveItem: () => true,
        isCancelRequested: () => false,
        onInstanceIdAssigned,
      },
    });
    expect(updateSegments).toHaveBeenCalledWith([]);
    expect(onInstanceIdAssigned).toHaveBeenCalledWith(null);
    const segCalls = updateSegments.mock.calls.map((c) =>
      (c[0] as TranscriptSegment[]).map((s) => s.id)
    );
    expect(segCalls).toEqual([['stale-1'], [], ['fresh-1'], ['seg-1']]);
  });

  it.each([true, false])(
    'refreshes 302 direct stream on STREAM_TRUNCATED with transcribed prefix=%s',
    async (hasPrefix) => {
      const resolveMock = vi
        .fn()
        .mockResolvedValueOnce({
          kind: 'directStream',
          url: 'https://cdnfhnfile.115cdn.net/signed-v1',
          audioStreamOrdinal: 0,
          userAgent: 'Sona-Desktop/1.0',
          redirected: true,
          allowAudioFallback: true,
        })
        .mockResolvedValueOnce({
          kind: 'directStream',
          url: 'https://cdnfhnfile.115cdn.net/signed-v2',
          audioStreamOrdinal: 0,
          userAgent: 'Sona-Desktop/1.0',
          redirected: true,
          allowAudioFallback: true,
        });
      const dlMock = vi.fn();
      const sleepMock = vi.fn().mockResolvedValue(undefined);
      vi.mocked(mockPorts.transcriptionService.transcribeFile)
        .mockImplementationOnce(async (_src, _onProgress, onSegment) => {
          if (hasPrefix) {
            onSegment?.({ id: 'leg1-a', start: 0, end: 1500, text: 'First half', isFinal: true });
            onSegment?.({
              id: 'leg1-b',
              start: 3020,
              end: 3022,
              text: 'Before disconnect',
              isFinal: true,
            });
          }
          throw new Error(
            'STREAM_TRUNCATED: Stream truncated at 3022.165s (TLS IO error) [resume_at_s=3022.165]'
          );
        })
        .mockImplementationOnce(async (_src, _onProgress, onSegment) => {
          const replay = [
            {
              id: 'leg2-dup',
              start: 3021.2,
              end: 3022.1,
              text: 'Before disconnect',
              isFinal: true,
            },
            {
              id: 'leg2-next',
              start: 3021.5,
              end: 12540,
              text: 'Disconnect, second half',
              isFinal: true,
            },
          ];
          for (const segment of replay) onSegment?.(segment);
          return replay;
        });

      const localProcessor = new BatchItemProcessor({
        ...mockPorts,
        downloadMediaServerAudio: dlMock,
        resolveMediaServerAudioSource: resolveMock,
        sleep: sleepMock,
      });
      const updateSegments = vi.fn();
      const item: BatchQueueItem = {
        id: 'item-302-resume',
        filename: 'Long Movie',
        filePath: '',
        sourceType: 'url_stream',
        streamUrl: 'http://emby.local:8096/Videos/131122/stream.mkv?Static=true',
        status: 'pending',
        progress: 0,
        segments: [],
        projectId: null,
        mediaServerContext: {
          serverId: 'srv-302',
          serverType: 'emby',
          serverUrl: 'http://emby.local:8096',
          itemId: '131122',
          itemName: 'Long Movie',
          audioStreamIndex: 1,
          subtitleMode: 'bilingual',
          targetLanguage: 'zh-CN',
          expectedDurationSeconds: 12541.932,
        },
      };

      await localProcessor.processBatchQueueItem({
        item,
        config: { ...DEFAULT_CONFIG, ffmpegEnabled: true },
        callbacks: {
          updateStatus: vi.fn(),
          updateSegments,
          onHistorySaved: vi.fn(),
          onExportComplete: vi.fn(),
          isActiveItem: () => true,
          isCancelRequested: () => false,
          onInstanceIdAssigned: vi.fn(),
        },
      });

      expect(dlMock).not.toHaveBeenCalled();
      expect(resolveMock).toHaveBeenCalledTimes(2);
      expect(sleepMock).toHaveBeenCalledWith(5000);
      expect(mockPorts.transcriptionService.transcribeFile).toHaveBeenCalledTimes(2);
      const secondCall = vi.mocked(mockPorts.transcriptionService.transcribeFile).mock.calls[1];
      expect(secondCall?.[0]).toBe('https://cdnfhnfile.115cdn.net/signed-v2');
      expect(secondCall?.[9]).toEqual({
        streamInputOptions: {
          audioStreamIndex: 0,
          userAgent: 'Sona-Desktop/1.0',
          expectedDurationSeconds: 12541.932,
          ...(hasPrefix ? { startOffsetSeconds: 3021.165 } : {}),
        },
      });
      const savedCall = vi.mocked(mockPorts.historyService.saveImportedFileToProject).mock.calls[0];
      const savedSegments = savedCall?.[1] as TranscriptSegment[];
      expect(resolveMock).toHaveBeenNthCalledWith(
        2,
        expect.objectContaining({ purpose: 'refreshDirect' })
      );
      expect(savedSegments.at(-1)?.text).toBe(
        hasPrefix ? 'second half' : 'Disconnect, second half'
      );
      expect(savedSegments.map((s) => s.id)).toEqual(
        hasPrefix ? ['leg1-a', 'leg1-b', 'leg2-next'] : ['leg2-dup', 'leg2-next']
      );
    }
  );

  it('retries transient resolveFn failure on outer 302 refresh and deduplicates multi-segment overlap windows', async () => {
    const resolveMock = vi
      .fn()
      .mockResolvedValueOnce({
        kind: 'directStream',
        url: 'https://cdnfhnfile.115cdn.net/signed-v1',
        audioStreamOrdinal: 0,
        userAgent: 'Sona-Desktop/1.0',
        redirected: true,
        allowAudioFallback: true,
      })
      .mockRejectedValueOnce(new Error('transient network timeout during refresh'))
      .mockResolvedValueOnce({
        kind: 'directStream',
        url: 'https://cdnfhnfile.115cdn.net/signed-v2',
        audioStreamOrdinal: 0,
        userAgent: 'Sona-Desktop/1.0',
        redirected: true,
        allowAudioFallback: true,
      });
    const sleepMock = vi.fn().mockResolvedValue(undefined);
    vi.mocked(mockPorts.transcriptionService.transcribeFile)
      .mockImplementationOnce(async (_src, _onProgress, onSegment) => {
        onSegment?.({ id: 's1', start: 100.0, end: 100.4, text: 'Yes', isFinal: true });
        onSegment?.({ id: 's2', start: 100.5, end: 101.0, text: 'Okay', isFinal: true });
        throw new Error('STREAM_TRUNCATED: truncated [resume_at_s=101.000]');
      })
      .mockResolvedValueOnce([
        // Two short segments inside the 1.0s overlap window must both deduplicate cleanly!
        { id: 'r1', start: 100.0, end: 100.4, text: 'Yes', isFinal: true },
        { id: 'r2', start: 100.5, end: 101.0, text: 'Okay', isFinal: true },
        { id: 'r3', start: 101.2, end: 105.0, text: 'Next line', isFinal: true },
      ]);

    const localProcessor = new BatchItemProcessor({
      ...mockPorts,
      resolveMediaServerAudioSource: resolveMock,
      sleep: sleepMock,
    });
    const item: BatchQueueItem = {
      id: 'item-302-resolve-retry',
      filename: 'Long Movie 2',
      filePath: '',
      sourceType: 'url_stream',
      streamUrl: 'http://emby.local:8096/Videos/999/stream.mkv?Static=true',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      mediaServerContext: {
        serverId: 'srv-302',
        serverType: 'emby',
        serverUrl: 'http://emby.local:8096',
        itemId: '999',
        itemName: 'Long Movie 2',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
        expectedDurationSeconds: 1000,
      },
    };

    await localProcessor.processBatchQueueItem({
      item,
      config: { ...DEFAULT_CONFIG, ffmpegEnabled: true },
      callbacks: {
        updateStatus: vi.fn(),
        updateSegments: vi.fn(),
        onHistorySaved: vi.fn(),
        onExportComplete: vi.fn(),
        isActiveItem: () => true,
        isCancelRequested: () => false,
        onInstanceIdAssigned: vi.fn(),
      },
    });

    // Round 1 resolve failed (5000ms), Round 2 resolve succeeded (15000ms)
    expect(resolveMock).toHaveBeenCalledTimes(3);
    expect(sleepMock).toHaveBeenNthCalledWith(1, 5000);
    expect(sleepMock).toHaveBeenNthCalledWith(2, 15000);
    const savedCall = vi.mocked(mockPorts.historyService.saveImportedFileToProject).mock.calls[0];
    const savedSegments = savedCall?.[1] as TranscriptSegment[];
    expect(savedSegments.map((s) => s.id)).toEqual(['s1', 's2', 'r3']);
  });

  it('registers and clears a cancellable instanceId during media server audio source resolution', async () => {
    const onInstanceIdAssigned = vi.fn();
    let capturedInstanceId: string | undefined;
    const resolveMock = vi.fn().mockImplementation(async (params: { instanceId?: string }) => {
      capturedInstanceId = params.instanceId;
      return {
        kind: 'directStream',
        url: 'https://cdn.example/signed',
        audioStreamOrdinal: 0,
        userAgent: 'Sona-Desktop/1.0',
        redirected: true,
        allowAudioFallback: true,
      };
    });

    const localProcessor = new BatchItemProcessor({
      ...mockPorts,
      resolveMediaServerAudioSource: resolveMock,
    });
    const item: BatchQueueItem = {
      id: 'item-resolve-cancel-id',
      filename: 'Movie',
      filePath: '',
      sourceType: 'url_stream',
      status: 'pending',
      progress: 0,
      segments: [],
      projectId: null,
      mediaServerContext: {
        serverId: 'srv-1',
        serverType: 'emby',
        serverUrl: 'http://emby.local:8096',
        itemId: 'item-42',
        itemName: 'Movie',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      },
    };

    await localProcessor.processBatchQueueItem({
      item,
      config: { ...DEFAULT_CONFIG, ffmpegEnabled: true },
      callbacks: {
        updateStatus: vi.fn(),
        updateSegments: vi.fn(),
        onHistorySaved: vi.fn(),
        onExportComplete: vi.fn(),
        isActiveItem: () => true,
        isCancelRequested: () => false,
        onInstanceIdAssigned,
      },
    });

    expect(capturedInstanceId).toMatch(/^media-resolve-/);
    expect(onInstanceIdAssigned).toHaveBeenNthCalledWith(1, capturedInstanceId);
    expect(onInstanceIdAssigned).toHaveBeenNthCalledWith(2, null);
  });
});
