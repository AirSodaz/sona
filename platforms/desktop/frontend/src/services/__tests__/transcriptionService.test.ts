import { beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => {
  const listenCallbacks: Record<string, (event: any) => void> = {};

  return {
    listenCallbacks,
    invoke: vi.fn(async (command: string, args?: unknown): Promise<any> => {
      void command;
      void args;
      return undefined;
    }),
    listen: vi.fn(async (eventName: string, callback: (event: any) => void) => {
      listenCallbacks[eventName] = callback;
      return () => {
        delete listenCallbacks[eventName];
      };
    }),
    loggerInfo: vi.fn(),
    loggerWarn: vi.fn(),
    loggerError: vi.fn(),
    loggerDebug: vi.fn(),
    config: {
      textReplacementSets: [],
      hotwordSets: [],
      punctuationModelPath: '',
      vadModelPath: '',
      vadBufferSize: 5.0,
      speakerSegmentationModelPath: '',
      speakerEmbeddingModelPath: '',
      speakerProfiles: [],
    } as Record<string, any>,
    getModelRules: vi.fn(() => ({
      requiresPunctuation: false,
      requiresVad: false,
    })),
  };
});

vi.mock('@tauri-apps/api/core', () => ({
  invoke: mocks.invoke,
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: mocks.listen,
}));

vi.mock('../../stores/configStore', () => ({
  DEFAULT_CONFIG: {
    textReplacementSets: [],
    hotwordSets: [],
    punctuationModelPath: '',
    vadModelPath: '',
    vadBufferSize: 5.0,
  },
  useConfigStore: {
    getState: vi.fn(() => ({
      config: mocks.config,
    })),
    setState: vi.fn((updater: any) => {
      const nextState = typeof updater === 'function' ? updater({ config: mocks.config }) : updater;
      if (nextState?.config) {
        mocks.config = nextState.config;
      }
    }),
    subscribe: vi.fn(() => () => undefined),
  },
}));

vi.mock('../modelService', () => ({
  PRESET_MODELS: [],
  PRESET_MODELS_MAP: new Map(),
  modelService: {
    getModelRules: mocks.getModelRules,
  },
}));

vi.mock('../../utils/logger', () => ({
  logger: {
    info: mocks.loggerInfo,
    warn: mocks.loggerWarn,
    error: mocks.loggerError,
    debug: mocks.loggerDebug,
  },
}));

async function loadTranscriptionService() {
  const module = await import('../transcriptionService');
  const { getEffectiveConfigSnapshot } = await import('../../stores/effectiveConfigStore');
  const { processBatchFile } = await import('../tauri/recognizer');

  class TestTranscriptionService extends module.TranscriptionService {
    constructor(instanceId: string) {
      super(instanceId, {
        getEffectiveConfigSnapshot,
        processBatchFile,
      });
    }
  }
  return TestTranscriptionService;
}

async function syncTranscriptConfig() {
  const { useTranscriptStore } = await import('../../test-utils/transcriptStoreTestUtils');
  useTranscriptStore.setState((state: any) => ({
    config: {
      ...state.config,
      ...mocks.config,
    },
  }));
}

function getInvokePayload(commandName: string): Record<string, unknown> | undefined {
  const calls = mocks.invoke.mock.calls as unknown as Array<[string, unknown]>;
  const call = calls.find(([command]) => command === commandName);
  return call?.[1] as Record<string, unknown> | undefined;
}

describe('TranscriptionService voice typing diagnostics', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.resetModules();

    for (const key of Object.keys(mocks.listenCallbacks)) {
      delete mocks.listenCallbacks[key];
    }

    mocks.config = {
      textReplacementSets: [],
      hotwordSets: [],
      punctuationModelPath: '',
      vadModelPath: '',
      vadBufferSize: 5.0,
      speakerSegmentationModelPath: '',
      speakerEmbeddingModelPath: '',
      speakerProfiles: [],
    };
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === 'create_external_live_source') {
        return {
          sourceToken: 'source-token-1',
          sourceId: 'source-1',
          sourceGeneration: 1,
          sourceCursor: 0,
        };
      }
      return undefined;
    });
  });

  it.each(['native', 'external'])(
    'keeps %s recording translation external across pause and resume',
    async (kind) => {
      const { registerRecordingTranslation } = await import('../recordingTranslationRuntime');
      const TranscriptionService = await loadTranscriptionService();
      await syncTranscriptConfig();
      const service = new TranscriptionService('record');
      service.setModelPath('path/to/model');
      const id = 'polished-recording';
      const unregister = registerRecordingTranslation(id, {
        translation: { enabled: true, targetLanguage: 'zh' },
        updateTranslation: vi.fn(),
      });
      try {
        const options = { callbackSessionId: id };
        if (kind === 'native') {
          await service.startNative(vi.fn(), vi.fn(), {
            ...options,
            sourceKind: 'microphone',
            deviceName: null,
          });
        } else {
          await service.startExternal(vi.fn(), vi.fn(), options);
        }
        await service.pauseStream();
        await service.resumeStream();
        const expected = { recordingSessionId: id, externalTranslation: true };
        if (kind === 'native') {
          expect(getInvokePayload('start_native_live_transcription')).toMatchObject(expected);
          expect(getInvokePayload('resume_native_live_transcription')).toMatchObject(expected);
        } else {
          const starts = mocks.invoke.mock.calls.filter(
            ([command]) => command === 'start_external_live_transcription'
          );
          expect(starts).toHaveLength(2);
          for (const call of starts) expect(call[1]).toMatchObject(expected);
        }
      } finally {
        unregister();
      }
    }
  );

  it('rejects when streaming ASR is not configured', async () => {
    const TranscriptionService = await loadTranscriptionService();
    await syncTranscriptConfig();
    const service = new TranscriptionService('record');
    const onUpdate = vi.fn();
    const onError = vi.fn();

    await expect(service.startExternal(onUpdate, onError)).rejects.toThrow('ASR is not configured');

    expect(onError).toHaveBeenCalledWith('ASR is not configured');
    expect(mocks.invoke).not.toHaveBeenCalledWith(
      'start_external_live_transcription',
      expect.anything()
    );
  });

  it('logs raw and processed voice-typing text before invoking the callback', async () => {
    const TranscriptionService = await loadTranscriptionService();
    await syncTranscriptConfig();
    const service = new TranscriptionService('voice-typing');
    const onSegment = vi.fn();
    const onError = vi.fn();

    service.setModelPath('path/to/model');
    await service.startExternal(onSegment, onError);

    mocks.listenCallbacks['recognizer-output-voice-typing']?.({
      payload: {
        id: 'seg-1',
        start: 0,
        end: 0.5,
        text: '测试123',
        isFinal: false,
      },
    });

    expect(onSegment).toHaveBeenCalledWith(
      expect.objectContaining({
        removeIds: [],
        upsertSegments: [
          expect.objectContaining({
            id: 'seg-1',
            text: '测试123',
            isFinal: false,
          }),
        ],
      })
    );
    expect(mocks.loggerInfo).toHaveBeenCalledWith(
      '[TranscriptionService:voice-typing] Prepared recognizer segment for callback',
      expect.objectContaining({
        instanceId: 'voice-typing',
        segmentId: 'seg-1',
        rawTextLength: 5,
        processedTextLength: 5,
        callbackInvoked: false,
        preview: '测试123',
      })
    );
    expect(mocks.loggerInfo).toHaveBeenCalledWith(
      '[TranscriptionService:voice-typing] Invoking callback',
      expect.objectContaining({
        instanceId: 'voice-typing',
        segmentIds: ['seg-1'],
        processedTextLength: 5,
        callbackInvoked: true,
      })
    );
    expect(mocks.invoke).toHaveBeenCalledWith(
      'prepare_live_transcription',
      expect.objectContaining({
        asrRequest: expect.objectContaining({
          postprocessOptions: {
            textReplacementSets: [],
            dropFinalDotSegments: true,
          },
        }),
      })
    );
    const initPayload = getInvokePayload('prepare_live_transcription');
    expect(initPayload).not.toHaveProperty('postprocessOptions');
    expect(initPayload).not.toHaveProperty('language');
  });

  it('does not apply frontend text replacements to recognizer events', async () => {
    mocks.config = {
      ...mocks.config,
      textReplacementSets: [
        {
          id: 'set-1',
          name: 'test',
          enabled: true,
          ignoreCase: false,
          rules: [
            {
              from: '测试123',
              to: '',
            },
          ],
        },
      ],
    };

    const TranscriptionService = await loadTranscriptionService();
    await syncTranscriptConfig();
    const service = new TranscriptionService('voice-typing');
    const onSegment = vi.fn();
    const onError = vi.fn();

    service.setModelPath('path/to/model');
    await service.startExternal(onSegment, onError);

    mocks.listenCallbacks['recognizer-output-voice-typing']?.({
      payload: {
        id: 'seg-2',
        start: 0,
        end: 0.5,
        text: '测试123',
        isFinal: false,
      },
    });

    expect(onSegment).toHaveBeenCalledWith(
      expect.objectContaining({
        removeIds: [],
        upsertSegments: [
          expect.objectContaining({
            id: 'seg-2',
            text: '测试123',
          }),
        ],
      })
    );
    expect(mocks.loggerInfo).toHaveBeenCalledWith(
      '[TranscriptionService:voice-typing] Prepared recognizer segment for callback',
      expect.objectContaining({
        instanceId: 'voice-typing',
        segmentId: 'seg-2',
        rawTextLength: 5,
        processedTextLength: 5,
      })
    );
    expect(mocks.invoke).toHaveBeenCalledWith(
      'prepare_live_transcription',
      expect.objectContaining({
        asrRequest: expect.objectContaining({
          postprocessOptions: {
            textReplacementSets: [],
            dropFinalDotSegments: true,
          },
        }),
      })
    );
  });

  it('sends null speakerProcessing for batch transcription when either speaker model is off', async () => {
    mocks.config = {
      ...mocks.config,
      batchModelPath: '/models/batch',
      batchSpeakerDiarizationEnabled: true,
      batchSpeakerSegmentationModelPath: '/models/speaker-segmentation',
      speakerEmbeddingModelPath: '',
      speakerProfiles: [{ id: 'profile-1', name: 'Alice', enabled: true, samples: [] }],
    };
    mocks.invoke.mockImplementation((async (...args: any[]) => {
      const [command] = args;
      if (command === 'process_batch_file') {
        return [];
      }
      return undefined;
    }) as any);

    const TranscriptionService = await loadTranscriptionService();
    await syncTranscriptConfig();
    const service = new TranscriptionService('record');

    await service.transcribeFile('C:/audio/demo.wav');

    expect(mocks.invoke).toHaveBeenCalledWith(
      'process_batch_file',
      expect.objectContaining({
        speakerProcessing: null,
      })
    );
  });

  it('keeps the live model path after batch transcription uses its own selection', async () => {
    mocks.config = {
      ...mocks.config,
      streamingModelPath: '/models/sensevoice-int8',
      batchModelPath: '/models/confucius4-r2t2',
    };
    mocks.invoke.mockImplementation((async (...args: any[]) => {
      const [command] = args;
      if (command === 'process_batch_file') {
        return [];
      }
      return undefined;
    }) as any);

    const TranscriptionService = await loadTranscriptionService();
    await syncTranscriptConfig();
    const service = new TranscriptionService('record');
    service.setModelPath('/models/sensevoice-int8');

    await service.transcribeFile('C:/audio/demo.wav');
    await service.prepare();

    expect(getInvokePayload('process_batch_file')?.asrRequest).toEqual(
      expect.objectContaining({ modelPath: '/models/confucius4-r2t2' })
    );
    expect(getInvokePayload('prepare_live_transcription')?.asrRequest).toEqual(
      expect.objectContaining({ modelPath: '/models/sensevoice-int8' })
    );
  });

  it('sends speakerProcessing for batch transcription when both speaker models are configured', async () => {
    mocks.config = {
      ...mocks.config,
      batchModelPath: '/models/batch',
      batchSpeakerDiarizationEnabled: true,
      batchSpeakerSegmentationModelPath: '/models/speaker-segmentation',
      batchSpeakerEmbeddingModelPath: '/models/speaker-embedding.onnx',
      speakerProfiles: [{ id: 'profile-1', name: 'Alice', enabled: true, samples: [] }],
    };
    mocks.invoke.mockImplementation((async (...args: any[]) => {
      const [command] = args;
      if (command === 'process_batch_file') {
        return [];
      }
      return undefined;
    }) as any);

    const TranscriptionService = await loadTranscriptionService();
    await syncTranscriptConfig();
    const service = new TranscriptionService('record');

    await service.transcribeFile('C:/audio/demo.wav');

    expect(mocks.invoke).toHaveBeenCalledWith(
      'process_batch_file',
      expect.objectContaining({
        speakerProcessing: {
          speakerSegmentationModelPath: '/models/speaker-segmentation',
          speakerEmbeddingModelPath: '/models/speaker-embedding.onnx',
          speakerProfiles: [
            {
              id: 'profile-1',
              name: 'Alice',
              enabled: true,
              scope: 'global',
              projectIds: [],
              samples: [],
            },
          ],
          sensitivity: 'balanced',
        },
      })
    );
  });
  it('triggers degradation notification when batch diarization is enabled without models for local engine', async () => {
    const { useSpeakerNotificationStore } = await import('../../stores/speakerNotificationStore');
    useSpeakerNotificationStore.getState().dismissNotice();
    expect(useSpeakerNotificationStore.getState().hasDegradedNotice).toBe(false);

    mocks.config = {
      ...mocks.config,
      batchModelPath: '/models/batch',
      batchSpeakerDiarizationEnabled: true,
      batchSpeakerSegmentationModelPath: '',
      batchSpeakerEmbeddingModelPath: '',
      speakerProfiles: [],
    };
    mocks.invoke.mockImplementation((async (...args: any[]) => {
      const [command] = args;
      if (command === 'process_batch_file') {
        return [];
      }
      return undefined;
    }) as any);

    const TranscriptionService = await loadTranscriptionService();
    await syncTranscriptConfig();
    const service = new TranscriptionService('record');

    await service.transcribeFile('C:/audio/demo.wav');

    expect(useSpeakerNotificationStore.getState().hasDegradedNotice).toBe(true);
  });

  it('does not trigger degradation notification for online batch transcription when local models are missing', async () => {
    const { useSpeakerNotificationStore } = await import('../../stores/speakerNotificationStore');
    useSpeakerNotificationStore.getState().dismissNotice();

    mocks.config = {
      ...mocks.config,
      batchSpeakerDiarizationEnabled: true,
      batchSpeakerSegmentationModelPath: '',
      batchSpeakerEmbeddingModelPath: '',
      speakerProfiles: [],
      asr: {
        selections: {
          batch: {
            engine: 'online',
            mode: 'batch',
            providerId: 'deepgram',
          },
        },
        providers: {
          online: {
            deepgram: {
              apiKey: 'test-key',
              speakerDiarization: true,
            },
          },
        },
      },
    };
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === 'process_batch_file') {
        return [];
      }
      return undefined;
    });

    const TranscriptionService = await loadTranscriptionService();
    await syncTranscriptConfig();
    const service = new TranscriptionService('record');

    await service.transcribeFile('C:/audio/demo.wav');

    expect(useSpeakerNotificationStore.getState().hasDegradedNotice).toBe(false);
  });

  it('triggers degradation notification on stop only for record instance, not caption or voiceTyping', async () => {
    const { useSpeakerNotificationStore } = await import('../../stores/speakerNotificationStore');
    useSpeakerNotificationStore.getState().dismissNotice();

    mocks.config = {
      ...mocks.config,
      liveSpeakerDiarizationEnabled: true,
      liveSpeakerEmbeddingModelPath: '',
    };
    const TranscriptionService = await loadTranscriptionService();
    await syncTranscriptConfig();

    const captionService = new TranscriptionService('caption');
    const captionInternal = captionService as unknown as {
      transport: string;
      nativeSourceKind: string;
    };
    captionInternal.transport = 'native';
    captionInternal.nativeSourceKind = 'microphone';
    await captionService.stop();
    expect(useSpeakerNotificationStore.getState().hasDegradedNotice).toBe(false);

    const recordService = new TranscriptionService('record');
    const recordInternal = recordService as unknown as {
      transport: string;
      nativeSourceKind: string;
    };
    recordInternal.transport = 'native';
    recordInternal.nativeSourceKind = 'microphone';
    await recordService.stop();
    expect(useSpeakerNotificationStore.getState().hasDegradedNotice).toBe(true);
  });
  it('does not trigger degradation notification on stop for record instance when using online live ASR', async () => {
    const { useSpeakerNotificationStore } = await import('../../stores/speakerNotificationStore');
    useSpeakerNotificationStore.getState().dismissNotice();

    mocks.config = {
      ...mocks.config,
      liveSpeakerDiarizationEnabled: true,
      liveSpeakerEmbeddingModelPath: '',
      asr: {
        ...mocks.config.asr,
        selections: {
          ...mocks.config.asr?.selections,
          live: {
            engine: 'online',
            providerId: 'volcengine-doubao',
          },
        },
      },
    };
    const TranscriptionService = await loadTranscriptionService();
    await syncTranscriptConfig();

    const recordService = new TranscriptionService('record');
    const recordInternal = recordService as unknown as {
      transport: string;
      nativeSourceKind: string;
      runningConfig: { engine: string };
    };
    recordInternal.transport = 'native';
    recordInternal.nativeSourceKind = 'microphone';
    recordInternal.runningConfig = { engine: 'online' };
    await recordService.stop();
    expect(useSpeakerNotificationStore.getState().hasDegradedNotice).toBe(false);
  });

  it('triggers degradation notification on stop for record instance when using external transport with local engine', async () => {
    const { useSpeakerNotificationStore } = await import('../../stores/speakerNotificationStore');
    useSpeakerNotificationStore.getState().dismissNotice();

    mocks.config = {
      ...mocks.config,
      liveSpeakerDiarizationEnabled: true,
      liveSpeakerEmbeddingModelPath: '',
    };
    const TranscriptionService = await loadTranscriptionService();
    await syncTranscriptConfig();

    const recordService = new TranscriptionService('record');
    const recordInternal = recordService as unknown as {
      transport: string;
      runningConfig: { engine: string };
    };
    recordInternal.transport = 'external';
    recordInternal.runningConfig = { engine: 'local' };
    await recordService.stop();
    expect(useSpeakerNotificationStore.getState().hasDegradedNotice).toBe(true);
  });

  it('passes postprocess options to batch and returns backend segments without local filtering', async () => {
    mocks.config = {
      ...mocks.config,
      batchModelPath: '/models/batch',
      textReplacementSets: [
        {
          id: 'set-1',
          name: 'test',
          enabled: true,
          ignoreCase: false,
          rules: [
            {
              from: 'apple',
              to: 'orange',
            },
          ],
        },
      ],
    };
    const backendSegments = [
      {
        id: 'seg-apple',
        text: 'apple',
        start: 0,
        end: 1,
        isFinal: true,
      },
      {
        id: 'seg-dot',
        text: '.',
        start: 1,
        end: 1.2,
        isFinal: true,
      },
    ];
    mocks.invoke.mockImplementation((async (...args: any[]) => {
      const [command] = args;
      if (command === 'process_batch_file') {
        return backendSegments;
      }
      return undefined;
    }) as any);

    const TranscriptionService = await loadTranscriptionService();
    await syncTranscriptConfig();
    const service = new TranscriptionService('record');

    const segments = await service.transcribeFile('C:/audio/demo.wav');

    expect(mocks.invoke).toHaveBeenCalledWith(
      'process_batch_file',
      expect.objectContaining({
        asrRequest: expect.objectContaining({
          postprocessOptions: {
            textReplacementSets: mocks.config.textReplacementSets,
            dropFinalDotSegments: true,
          },
        }),
      })
    );
    const batchPayload = getInvokePayload('process_batch_file');
    expect(batchPayload).not.toHaveProperty('postprocessOptions');
    expect(batchPayload).not.toHaveProperty('language');
    expect(segments.map((segment) => ({ id: segment.id, text: segment.text }))).toEqual([
      { id: 'seg-apple', text: 'apple' },
      { id: 'seg-dot', text: '.' },
    ]);
  });

  it('forwards correlated batch progress and incremental transcript events', async () => {
    mocks.config = { ...mocks.config, batchModelPath: '/models/batch' };
    const onProgress = vi.fn();
    const onSegment = vi.fn();
    const onRemove = vi.fn();
    mocks.invoke.mockImplementation((async (...args: any[]) => {
      const [command, payload] = args;
      if (command !== 'process_batch_file') {
        return undefined;
      }

      const instanceId = payload.instanceId as string;
      mocks.listenCallbacks['batch-progress']?.({
        payload: ['C:/audio/demo.wav', 64, instanceId],
      });
      mocks.listenCallbacks[`recognizer-output-${instanceId}`]?.({
        payload: {
          removeIds: ['retired'],
          upsertSegments: [
            {
              id: 'partial-1',
              text: 'Partial text',
              start: 0,
              end: 2,
              isFinal: false,
            },
          ],
        },
      });
      return [
        {
          id: 'partial-1',
          text: 'Final text',
          start: 0,
          end: 2,
          isFinal: true,
        },
      ];
    }) as any);

    const TranscriptionService = await loadTranscriptionService();
    await syncTranscriptConfig();
    const service = new TranscriptionService('record');

    await service.transcribeFile(
      'C:/audio/demo.wav',
      onProgress,
      onSegment,
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      onRemove
    );
    expect(onRemove).toHaveBeenCalledWith(['retired']);

    expect(onProgress).toHaveBeenCalledWith(64);
    expect(onProgress).toHaveBeenLastCalledWith(100);
    expect(onSegment).toHaveBeenCalledWith(
      expect.objectContaining({
        id: 'partial-1',
        text: 'Partial text',
        isFinal: false,
      })
    );
    expect(mocks.listenCallbacks['batch-progress']).toBeUndefined();
  });

  it('starts an online Volcengine streaming recognizer with the requested input gain', async () => {
    mocks.config = {
      ...mocks.config,
      language: 'zh',
      enableITN: true,
      asr: {
        selections: {
          live: {
            engine: 'online',
            mode: 'streaming',
            modelId: null,
            modelPath: '',
            providerId: 'volcengine-doubao',
            profileId: 'volcengine-doubao-default',
          },
          caption: {
            engine: 'local',
            mode: 'streaming',
            modelId: null,
            modelPath: '',
          },
          voiceTyping: {
            engine: 'local',
            mode: 'streaming',
            modelId: null,
            modelPath: '',
          },
          batch: {
            engine: 'local',
            mode: 'batch',
            modelId: null,
            modelPath: '',
          },
        },
        providers: {
          online: {
            'volcengine-doubao': {
              apiKey: 'volc-test-key',
              streamingEndpoint: 'wss://openspeech.bytedance.com/api/v3/sauc/bigmodel_async',
              streamingResourceId: 'volc.seedasr.sauc.duration',
              batchEndpoint: 'https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash',
              batchResourceId: 'volc.bigasr.auc_turbo',
            },
          },
        },
      },
    };

    const TranscriptionService = await loadTranscriptionService();
    await syncTranscriptConfig();
    const service = new TranscriptionService('record');

    await service.startExternal(vi.fn(), vi.fn(), { gain: 2.25 });

    expect(mocks.invoke).toHaveBeenCalledWith(
      'prepare_live_transcription',
      expect.objectContaining({
        asrRequest: expect.objectContaining({
          engine: 'online',
          mode: 'streaming',
          onlineProvider: expect.objectContaining({
            providerId: 'volcengine-doubao',
            profileId: 'volcengine-doubao-default',
            config: expect.objectContaining({
              apiKey: 'volc-test-key',
              streamingResourceId: 'volc.seedasr.sauc.duration',
            }),
          }),
        }),
      })
    );
    const initPayload = getInvokePayload('prepare_live_transcription');
    expect(initPayload).not.toHaveProperty('modelPath');
    expect(initPayload).not.toHaveProperty('language');
    expect(mocks.invoke).toHaveBeenCalledWith(
      'start_external_live_transcription',
      expect.objectContaining({
        consumerId: 'record',
        sourceToken: 'source-token-1',
        gain: 2.25,
      })
    );
  });

  it('transcribes an online Volcengine batch request without setting a local model path', async () => {
    mocks.config = {
      ...mocks.config,
      asr: {
        selections: {
          live: {
            engine: 'local',
            mode: 'streaming',
            modelId: null,
            modelPath: '',
          },
          caption: {
            engine: 'local',
            mode: 'streaming',
            modelId: null,
            modelPath: '',
          },
          voiceTyping: {
            engine: 'local',
            mode: 'streaming',
            modelId: null,
            modelPath: '',
          },
          batch: {
            engine: 'online',
            mode: 'batch',
            modelId: null,
            modelPath: '',
            providerId: 'volcengine-doubao',
            profileId: 'volcengine-doubao-default',
          },
        },
        providers: {
          online: {
            'volcengine-doubao': {
              apiKey: 'volc-test-key',
              streamingEndpoint: 'wss://openspeech.bytedance.com/api/v3/sauc/bigmodel_async',
              streamingResourceId: 'volc.seedasr.sauc.duration',
              batchEndpoint: 'https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash',
              batchResourceId: 'volc.bigasr.auc_turbo',
            },
          },
        },
      },
    };
    mocks.invoke.mockImplementation((async (...args: any[]) => {
      const [command] = args;
      if (command === 'process_batch_file') {
        return [
          {
            id: 'volc-1',
            text: '关闭透传。',
            start: 0.45,
            end: 1.53,
            isFinal: true,
          },
        ];
      }
      return undefined;
    }) as any);

    const TranscriptionService = await loadTranscriptionService();
    await syncTranscriptConfig();
    const service = new TranscriptionService('record');

    const segments = await service.transcribeFile('C:/audio/demo.wav');

    expect(mocks.invoke).toHaveBeenCalledWith(
      'process_batch_file',
      expect.objectContaining({
        asrRequest: expect.objectContaining({
          engine: 'online',
          mode: 'batch',
          onlineProvider: expect.objectContaining({
            providerId: 'volcengine-doubao',
            config: expect.objectContaining({
              apiKey: 'volc-test-key',
              batchResourceId: 'volc.bigasr.auc_turbo',
            }),
          }),
        }),
      })
    );
    const batchPayload = getInvokePayload('process_batch_file');
    expect(batchPayload).not.toHaveProperty('modelPath');
    expect(batchPayload).not.toHaveProperty('language');
    expect(segments).toEqual([
      expect.objectContaining({
        id: 'volc-1',
        text: '关闭透传。',
      }),
    ]);
  });

  it('pauses native live stream before preparing the new config on restartStream', async () => {
    const order: string[] = [];
    mocks.config = {
      ...mocks.config,
      streamingModelPath: '/models/streaming',
      asr: {
        ...mocks.config.asr,
        selections: {
          ...mocks.config.asr?.selections,
          live: {
            engine: 'local',
            mode: 'streaming',
            modelId: 'sensevoice',
            modelPath: '/models/streaming',
          },
          voiceTyping: {
            engine: 'local',
            mode: 'streaming',
            modelId: 'sensevoice',
            modelPath: '/models/streaming',
          },
        },
      },
    };
    mocks.invoke.mockImplementation((async (command: string) => {
      order.push(command);
      if (command === 'resume_native_live_transcription') {
        return {
          subscription: { sourceId: 'src-1', sourceGeneration: 1 },
          sourceKind: 'microphone',
        };
      }
      return undefined;
    }) as any);

    const TranscriptionService = await loadTranscriptionService();
    await syncTranscriptConfig();
    const service = new TranscriptionService('voice-typing');
    const internal = service as unknown as {
      transport: string;
      nativeSourceKind: string;
    };
    internal.transport = 'native';
    internal.nativeSourceKind = 'microphone';

    await service.restartStream();

    const pauseIndex = order.indexOf('pause_native_live_transcription');
    const prepareIndex = order.indexOf('prepare_live_transcription');
    const resumeIndex = order.indexOf('resume_native_live_transcription');
    expect(pauseIndex).toBeGreaterThanOrEqual(0);
    expect(prepareIndex).toBeGreaterThan(pauseIndex);
    expect(resumeIndex).toBeGreaterThan(prepareIndex);
  });

  it('releases paused native capture when prepareLiveTranscription fails during restartStream', async () => {
    mocks.config = {
      ...mocks.config,
      streamingModelPath: '/models/streaming',
      asr: {
        ...mocks.config.asr,
        selections: {
          ...mocks.config.asr?.selections,
          live: {
            engine: 'local',
            mode: 'streaming',
            modelId: 'sensevoice',
            modelPath: '/models/streaming',
          },
          voiceTyping: {
            engine: 'local',
            mode: 'streaming',
            modelId: 'sensevoice',
            modelPath: '/models/streaming',
          },
        },
      },
    };
    mocks.invoke.mockImplementation((async (command: string) => {
      if (command === 'prepare_live_transcription') {
        throw new Error('model load failed');
      }
      return undefined;
    }) as any);

    const TranscriptionService = await loadTranscriptionService();
    await syncTranscriptConfig();
    const service = new TranscriptionService('voice-typing');
    const internal = service as unknown as {
      transport: string;
      nativeSourceKind: string | null;
    };
    internal.transport = 'native';
    internal.nativeSourceKind = 'microphone';

    await expect(service.restartStream()).rejects.toThrow('model load failed');
    expect(mocks.invoke).toHaveBeenCalledWith(
      'stop_native_live_transcription',
      expect.objectContaining({
        consumerId: 'voice-typing',
        sourceKind: 'microphone',
      })
    );
    expect(internal.transport).toBe('idle');
    expect(internal.nativeSourceKind).toBeNull();
  });
});
