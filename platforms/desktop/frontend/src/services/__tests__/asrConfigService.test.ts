import { describe, expect, it, vi } from 'vitest';
import onlineAsrProviderManifest from '../../../../../../core/src/ports/online-asr-providers.json';
import { buildTestConfig } from '../../test-utils/configTestUtils';
import type { AppConfig } from '../../types/config';
import {
  asrConfigService,
  buildModelSelectionPatch,
  createVolcengineDoubaoSelection,
  DEFAULT_VOLCENGINE_DOUBAO_ASR_CONFIG,
  isAsrRequestConfigured,
  isBatchVadExemptModel,
  isBatchVadForced,
  isVolcengineFlashBatchMode,
  resolveAsrTranscriptionRequest,
  syncLegacyAsrSelectionFields,
  VOLCENGINE_DOUBAO_FLASH_BATCH_ENDPOINT,
  VOLCENGINE_DOUBAO_FLASH_BATCH_RESOURCE_ID,
} from '../asrConfigService';

const mocks = vi.hoisted(() => {
  const presetModels = [
    {
      id: 'local-live',
      name: 'Local Live',
      description: '',
      url: '',
      type: 'zipformer',
      modes: ['streaming'],
      language: 'zh',
      size: '1 MB',
      engine: 'sherpa-onnx',
      rules: { requiresVad: true, requiresPunctuation: false },
      fileConfig: {
        encoder: 'encoder.onnx',
        decoder: 'decoder.onnx',
        joiner: 'joiner.onnx',
        tokens: 'tokens.txt',
      },
      filename: 'local-live',
    },
    {
      id: 'local-batch',
      name: 'Local Batch',
      description: '',
      url: '',
      type: 'sensevoice',
      modes: ['batch'],
      language: 'zh',
      size: '1 MB',
      engine: 'sherpa-onnx',
      rules: { requiresVad: true, requiresPunctuation: true },
      fileConfig: {
        model: 'model.onnx',
        tokens: 'tokens.txt',
      },
      filename: 'local-batch',
    },
    {
      id: 'confucius4-r2t2-q8-gguf',
      name: 'Confucius4-R2T2',
      description: '',
      url: '',
      type: 'qwen3-asr',
      modes: ['streaming', 'batch'],
      language: 'zh',
      size: '2 GB',
      engine: 'llama-cpp',
      rules: { requiresVad: true, requiresPunctuation: false },
      fileConfig: {
        model: 'Confucius4-R2T2-Q8_0.gguf',
        mmproj: 'mmproj-Confucius4-R2T2-Q8_0.gguf',
      },
      filename: 'confucius4-r2t2-q8-gguf',
    },
  ] as any[];
  return { presetModels };
});

vi.mock('../modelService', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../modelService')>();
  return {
    ...actual,
    PRESET_MODELS: mocks.presetModels,
    PRESET_MODELS_MAP: new Map(mocks.presetModels.map((model) => [model.id, model])),
    modelService: {
      getModelRules: vi.fn((modelId: string) => {
        const found = mocks.presetModels.find((m) => m.id === modelId);
        if (found?.rules) return found.rules;
        return {
          requiresVad: true,
          requiresPunctuation: modelId === 'local-batch',
        };
      }),
    },
  };
});

function buildAsrConfig(overrides: Partial<AppConfig> = {}): AppConfig {
  return buildTestConfig({
    asr: {
      selections: {
        live: {
          engine: 'local',
          mode: 'streaming',
          modelId: 'local-live',
          modelPath: 'C:/models/local-live',
        },
        caption: {
          engine: 'local',
          mode: 'streaming',
          modelId: 'local-live',
          modelPath: 'C:/models/local-live',
        },
        voiceTyping: {
          engine: 'local',
          mode: 'streaming',
          modelId: 'local-live',
          modelPath: 'C:/models/local-live',
        },
        batch: {
          engine: 'local',
          mode: 'batch',
          modelId: 'local-batch',
          modelPath: 'C:/models/local-batch',
        },
      },
    },
    streamingModelPath: 'C:/legacy/live',
    batchModelPath: 'C:/legacy/batch',
    liveVadModelPath: 'C:/models/silero_vad.onnx',
    batchVadModelPath: 'C:/models/silero_vad.onnx',
    livePunctuationModelPath: 'C:/models/punct',
    batchPunctuationModelPath: 'C:/models/punct',
    liveVadBufferSize: 8,
    batchVadBufferSize: 8,
    enableITN: true,
    language: 'zh',
    enableTimeline: true,
    hotwordSets: [
      {
        id: 'hotwords',
        name: 'Hotwords',
        enabled: true,
        rules: [
          { id: 'hw-1', text: 'Sona' },
          { id: 'hw-2', text: '  ' },
        ],
      },
    ],
    textReplacementSets: [
      {
        id: 'replace',
        name: 'Replace',
        enabled: true,
        ignoreCase: false,
        rules: [{ id: 'r-1', from: 'foo', to: 'bar' }],
      },
    ],
    ...overrides,
  });
}

describe('asrConfigService', () => {
  it('resolves a local sherpa streaming request from the ASR live selection', () => {
    const request = resolveAsrTranscriptionRequest(buildAsrConfig(), 'live');

    expect(request).toMatchObject({
      engine: 'local',
      mode: 'streaming',
      modelId: 'local-live',
      modelPath: 'C:/models/local-live',
      modelType: 'zipformer',
      language: 'zh',
      enableItn: true,
      vadModel: 'C:/models/silero_vad.onnx',
      punctuationModel: null,
      vadBuffer: 8,
      hotwords: 'Sona',
      gpuAcceleration: 'auto',
      normalizationOptions: {
        enableTimeline: true,
      },
      postprocessOptions: {
        textReplacementSets: [
          {
            id: 'replace',
            name: 'Replace',
            enabled: true,
            ignoreCase: false,
            rules: [{ id: 'r-1', from: 'foo', to: 'bar' }],
          },
        ],
        dropFinalDotSegments: true,
      },
    });
    expect((request as any).fileConfig).toEqual({
      encoder: 'encoder.onnx',
      decoder: 'decoder.onnx',
      joiner: 'joiner.onnx',
      tokens: 'tokens.txt',
    });
  });

  it('resolves a local sherpa batch request with punctuation, VAD, and speaker settings', () => {
    const request = resolveAsrTranscriptionRequest(
      buildAsrConfig({ batchAlignmentModelPath: 'C:/models/mms_fa' }),
      'batch'
    );

    expect(request).toMatchObject({
      engine: 'local',
      mode: 'batch',
      modelId: 'local-batch',
      modelPath: 'C:/models/local-batch',
      modelType: 'sensevoice',
      vadModel: 'C:/models/silero_vad.onnx',
      punctuationModel: 'C:/models/punct',
      alignmentModel: 'C:/models/mms_fa',
      vadBuffer: 8,
      batchSegmentationMode: 'vad',
      gpuAcceleration: 'auto',
    });
    expect(request.engine === 'local' ? request.fileConfig : undefined).toEqual({
      model: 'model.onnx',
      tokens: 'tokens.txt',
    });
  });

  it('resolves a local sherpa live request with alignmentModel when liveAlignmentModelPath is set', () => {
    const request = resolveAsrTranscriptionRequest(
      buildAsrConfig({ liveAlignmentModelPath: 'C:/models/live_mms_fa' }),
      'live'
    );

    expect(request).toMatchObject({
      engine: 'local',
      mode: 'streaming',
      alignmentModel: 'C:/models/live_mms_fa',
    });
  });

  it('resolves a local sherpa request with custom gpuAcceleration configuration', () => {
    const request = resolveAsrTranscriptionRequest(
      buildAsrConfig({
        gpuAcceleration: 'cuda',
      }),
      'live'
    );

    expect(request).toMatchObject({
      gpuAcceleration: 'cuda',
    });
  });

  it('resolves a local sherpa batch request without VAD when batch VAD is disabled for exempt models (e.g. Qwen3 ASR)', () => {
    const base = buildAsrConfig({ batchVadEnabled: false });
    const request = resolveAsrTranscriptionRequest(
      {
        ...base,
        asr: {
          ...base.asr!,
          selections: {
            ...base.asr!.selections,
            batch: {
              engine: 'local',
              modelPath: 'C:/models/qwen3-asr-0.6b-q8-gguf',
              modelId: 'qwen3-asr-0.6b-q8-gguf',
              mode: 'batch',
            },
          },
        },
      },
      'batch'
    );

    expect(request).toMatchObject({
      engine: 'local',
      mode: 'batch',
      modelId: 'qwen3-asr-0.6b-q8-gguf',
      modelPath: 'C:/models/qwen3-asr-0.6b-q8-gguf',
      vadModel: null,
      punctuationModel: null,
      vadBuffer: 8,
      batchSegmentationMode: 'whole',
    });
  });
  it('resolves a local batch request without VAD when batch VAD is disabled for Confucius4-R2T2', () => {
    const base = buildAsrConfig({ batchVadEnabled: false });
    const request = resolveAsrTranscriptionRequest(
      {
        ...base,
        asr: {
          ...base.asr!,
          selections: {
            ...base.asr!.selections,
            batch: {
              engine: 'local',
              modelPath: 'C:/models/confucius4-r2t2-q8-gguf',
              modelId: 'confucius4-r2t2-q8-gguf',
              mode: 'batch',
            },
          },
        },
      },
      'batch'
    );

    expect(request).toMatchObject({
      engine: 'local',
      localEngine: 'llama-cpp',
      mode: 'batch',
      modelId: 'confucius4-r2t2-q8-gguf',
      modelPath: 'C:/models/confucius4-r2t2-q8-gguf',
      modelType: 'qwen3-asr',
      vadModel: null,
      punctuationModel: null,
      vadBuffer: 8,
      batchSegmentationMode: 'whole',
    });
  });

  it('resolves a local batch request with VAD when batch VAD is enabled for Confucius4-R2T2', () => {
    const base = buildAsrConfig({ batchVadEnabled: true });
    const request = resolveAsrTranscriptionRequest(
      {
        ...base,
        asr: {
          ...base.asr!,
          selections: {
            ...base.asr!.selections,
            batch: {
              engine: 'local',
              modelPath: 'C:/models/confucius4-r2t2-q8-gguf',
              modelId: 'confucius4-r2t2-q8-gguf',
              mode: 'batch',
            },
          },
        },
      },
      'batch'
    );

    expect(request).toMatchObject({
      engine: 'local',
      localEngine: 'llama-cpp',
      mode: 'batch',
      modelId: 'confucius4-r2t2-q8-gguf',
      modelPath: 'C:/models/confucius4-r2t2-q8-gguf',
      modelType: 'qwen3-asr',
      vadModel: 'C:/models/silero_vad.onnx',
      punctuationModel: null,
      vadBuffer: 8,
      batchSegmentationMode: 'vad',
    });
  });
  it('evaluates isBatchVadExemptModel cleanly for exempt and non-exempt models', () => {
    expect(isBatchVadExemptModel({ type: 'qwen3-asr' })).toBe(true);
    expect(isBatchVadExemptModel({ type: 'parakeet-tdt' })).toBe(true);
    expect(isBatchVadExemptModel({ id: 'confucius4-r2t2-q8-gguf' })).toBe(true);
    expect(isBatchVadExemptModel({ path: 'C:/models/Confucius4-R2T2-Q8_0.gguf' })).toBe(true);
    expect(isBatchVadExemptModel({ id: 'qwen3-asr-0.6b-q8-gguf' })).toBe(true);
    expect(isBatchVadExemptModel({ path: 'C:/models/qwen3_asr.gguf' })).toBe(true);
    expect(isBatchVadExemptModel({ id: 'sherpa-onnx-sense-voice-zh-en' })).toBe(false);
    expect(isBatchVadExemptModel({ id: 'confucius4-t3po' })).toBe(false);
    expect(isBatchVadExemptModel({ path: 'C:/models/Confucius4_R2T2_Q8_0.gguf' })).toBe(true);
    expect(isBatchVadExemptModel({ path: 'C:/models/confucius4_r2t2.gguf' })).toBe(true);
    expect(isBatchVadExemptModel({ path: '/models/confucius4_r2t2/model.gguf' })).toBe(true);
    expect(
      isBatchVadExemptModel({
        type: 'qwen3-asr',
        id: 'sherpa-onnx-rumble-2-flash-int8-2026-12-04',
      })
    ).toBe(false);
    expect(
      isBatchVadExemptModel({
        type: 'qwen3-asr',
        path: '/models/sherpa-onnx-rumble-2-flash-int8-2026-12-04',
      })
    ).toBe(false);
    expect(
      isBatchVadExemptModel({
        type: 'qwen3-asr',
        path: 'C:/Users/grumble/models/sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25',
      })
    ).toBe(true);
    expect(
      isBatchVadExemptModel({
        type: 'parakeet-tdt',
        path: 'C:/Users/grumble/models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8',
      })
    ).toBe(true);
    expect(
      isBatchVadExemptModel({
        type: 'qwen3-asr',
        path: 'C:/models/rumble-2-flash/encoder.int8.onnx',
      })
    ).toBe(false);
  });
  it('evaluates isBatchVadForced correctly on AsrModelSelection', () => {
    expect(
      isBatchVadForced({
        engine: 'local',
        modelId: 'qwen3-asr-0.6b-q8-gguf',
        modelPath: '',
        mode: 'batch',
      })
    ).toBe(false);
    expect(
      isBatchVadForced({
        engine: 'local',
        modelId: 'confucius4-r2t2-q8-gguf',
        modelPath: '',
        mode: 'batch',
      })
    ).toBe(false);
    expect(
      isBatchVadForced({
        engine: 'local',
        modelId: 'local-batch',
        modelPath: '',
        mode: 'batch',
      })
    ).toBe(true);
    expect(
      isBatchVadForced({
        engine: 'online',
        modelPath: '',
        mode: 'batch',
      })
    ).toBe(false);
    expect(isBatchVadForced(null)).toBe(false);
    expect(isBatchVadForced(undefined)).toBe(false);
    expect(
      isBatchVadForced({
        engine: 'local',
        modelId: null,
        modelPath: '',
        mode: 'batch',
      })
    ).toBe(false);
    expect(
      isBatchVadForced({
        engine: 'local',
        modelPath: 'C:/models/Confucius4_R2T2_Q8_0.gguf',
      } as unknown as Parameters<typeof isBatchVadForced>[0])
    ).toBe(false);
  });
  it('forces batch VAD segmentation for non-exempt models even when batch VAD is disabled in config', () => {
    const request = resolveAsrTranscriptionRequest(
      buildAsrConfig({
        batchVadEnabled: false,
      }),
      'batch'
    );

    expect(request).toMatchObject({
      engine: 'local',
      mode: 'batch',
      modelId: 'local-batch',
      modelPath: 'C:/models/local-batch',
      batchSegmentationMode: 'vad',
      vadModel: 'C:/models/silero_vad.onnx',
    });
  });

  it('forces batch VAD segmentation for FunASR Nano even when batch VAD is disabled in config', () => {
    const base = buildAsrConfig({ batchVadEnabled: false });
    const request = resolveAsrTranscriptionRequest(
      {
        ...base,
        asr: {
          ...base.asr!,
          selections: {
            ...base.asr!.selections,
            batch: {
              engine: 'local',
              modelPath: 'C:/models/sherpa-onnx-funasr-nano-int8-2025-12-30',
              modelId: 'sherpa-onnx-funasr-nano-int8-2025-12-30',
              mode: 'batch',
            },
          },
        },
      },
      'batch'
    );

    expect(request).toMatchObject({
      engine: 'local',
      mode: 'batch',
      batchSegmentationMode: 'vad',
      vadModel: 'C:/models/silero_vad.onnx',
    });
  });

  it('falls back to legacy model paths when ASR selections are missing', () => {
    const request = resolveAsrTranscriptionRequest(
      buildTestConfig({
        streamingModelPath: 'C:/legacy/live',
        batchModelPath: 'C:/legacy/batch',
        liveVadBufferSize: 5,
        asr: undefined,
      }),
      'voiceTyping'
    );

    expect(request).toMatchObject({
      engine: 'local',
      mode: 'streaming',
      modelPath: 'C:/legacy/live',
      modelType: 'sensevoice',
    });
  });

  it('updates new ASR selections and legacy fields together', () => {
    const config = buildAsrConfig();
    const patch = syncLegacyAsrSelectionFields(config, 'batch', {
      modelId: 'local-batch',
      modelPath: 'D:/models/local-batch',
    });

    expect(patch.batchModelPath).toBe('D:/models/local-batch');
    expect(patch.streamingModelPath).toBeUndefined();
    expect(patch.asr?.selections.batch).toMatchObject({
      engine: 'local',
      mode: 'batch',
      modelId: 'local-batch',
      modelPath: 'D:/models/local-batch',
    });
    expect(patch.asr?.selections.live.modelPath).toBe('C:/models/local-live');
  });

  it('normalizes legacy Volcengine Doubao selections into online provider requests without local model paths', () => {
    const config = buildAsrConfig({
      asr: {
        selections: {
          live: createVolcengineDoubaoSelection('streaming'),
          caption: createVolcengineDoubaoSelection('streaming'),
          voiceTyping: createVolcengineDoubaoSelection('streaming'),
          batch: createVolcengineDoubaoSelection('batch'),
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
    } as Partial<AppConfig>);

    const live = resolveAsrTranscriptionRequest(config, 'live');
    const batch = resolveAsrTranscriptionRequest(config, 'batch');

    expect(live).toMatchObject({
      engine: 'online',
      mode: 'streaming',
      onlineProvider: {
        providerId: 'volcengine-doubao',
        profileId: 'volcengine-doubao-default',
        config: {
          apiKey: 'volc-test-key',
          streamingEndpoint: 'wss://openspeech.bytedance.com/api/v3/sauc/bigmodel_async',
          streamingResourceId: 'volc.seedasr.sauc.duration',
        },
      },
    });
    expect(batch).toMatchObject({
      engine: 'online',
      mode: 'batch',
      onlineProvider: {
        providerId: 'volcengine-doubao',
        config: {
          batchEndpoint: 'https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash',
          batchResourceId: 'volc.bigasr.auc_turbo',
        },
      },
    });
    expect('volcengine' in live).toBe(false);
    expect(isAsrRequestConfigured(live)).toBe(true);
    expect(isAsrRequestConfigured(batch)).toBe(true);
  });

  it('keeps the default Volcengine local batch provider on flash recognize mode', () => {
    const volcengineManifest = onlineAsrProviderManifest.providers.find(
      (provider) => provider.id === 'volcengine-doubao'
    );

    expect(volcengineManifest?.defaults.batchEndpoint).toBe(VOLCENGINE_DOUBAO_FLASH_BATCH_ENDPOINT);
    expect(volcengineManifest?.defaults.batchResourceId).toBe(
      VOLCENGINE_DOUBAO_FLASH_BATCH_RESOURCE_ID
    );
    expect(DEFAULT_VOLCENGINE_DOUBAO_ASR_CONFIG).toMatchObject({
      batchEndpoint: VOLCENGINE_DOUBAO_FLASH_BATCH_ENDPOINT,
      batchResourceId: VOLCENGINE_DOUBAO_FLASH_BATCH_RESOURCE_ID,
    });
    expect(isVolcengineFlashBatchMode(DEFAULT_VOLCENGINE_DOUBAO_ASR_CONFIG)).toBe(true);
  });

  it('normalizes saved Volcengine async batch modes back to flash for local batch import', () => {
    const config = buildAsrConfig({
      asr: {
        selections: {
          live: createVolcengineDoubaoSelection('streaming'),
          caption: createVolcengineDoubaoSelection('streaming'),
          voiceTyping: createVolcengineDoubaoSelection('streaming'),
          batch: createVolcengineDoubaoSelection('batch'),
        },
        providers: {
          volcengineDoubao: {
            apiKey: 'volc-test-key',
            streamingEndpoint: 'wss://openspeech.bytedance.com/api/v3/sauc/bigmodel_async',
            streamingResourceId: 'volc.seedasr.sauc.duration',
            batchEndpoint: 'https://openspeech.bytedance.com/api/v3/auc/bigmodel/idle/submit',
            batchResourceId: 'volc.bigasr.auc_idle',
          },
        },
      },
    } as Partial<AppConfig>);

    const request = resolveAsrTranscriptionRequest(config, 'batch');

    expect((request as any).onlineProvider).toMatchObject({
      providerId: 'volcengine-doubao',
      config: {
        batchEndpoint: VOLCENGINE_DOUBAO_FLASH_BATCH_ENDPOINT,
        batchResourceId: VOLCENGINE_DOUBAO_FLASH_BATCH_RESOURCE_ID,
      },
    });
    expect(isAsrRequestConfigured(request)).toBe(true);
  });

  it('treats Volcengine Doubao as not ready until API key and resource ids are configured', () => {
    const config = buildAsrConfig({
      asr: {
        selections: {
          live: createVolcengineDoubaoSelection('streaming'),
          caption: createVolcengineDoubaoSelection('streaming'),
          voiceTyping: createVolcengineDoubaoSelection('streaming'),
          batch: createVolcengineDoubaoSelection('batch'),
        },
      },
    } as Partial<AppConfig>);

    expect(isAsrRequestConfigured(resolveAsrTranscriptionRequest(config, 'live'))).toBe(false);
    expect(isAsrRequestConfigured(resolveAsrTranscriptionRequest(config, 'batch'))).toBe(false);
    expect(isAsrRequestConfigured(resolveAsrTranscriptionRequest(buildAsrConfig(), 'live'))).toBe(
      true
    );
  });

  it('preserves Volcengine streaming provider config and keeps local batch on flash when updating a local legacy selection', () => {
    const config = buildAsrConfig({
      asr: {
        selections: {
          live: createVolcengineDoubaoSelection('streaming'),
          caption: createVolcengineDoubaoSelection('streaming'),
          voiceTyping: createVolcengineDoubaoSelection('streaming'),
          batch: {
            engine: 'local',
            mode: 'batch',
            modelId: 'local-batch',
            modelPath: 'C:/models/local-batch',
          },
        },
        providers: {
          volcengineDoubao: {
            apiKey: 'volc-test-key',
            streamingEndpoint: 'wss://custom.example.com/stream',
            streamingResourceId: 'volc.seedasr.sauc.concurrent',
            batchEndpoint: 'https://custom.example.com/flash',
            batchResourceId: 'volc.bigasr.auc_turbo',
          },
        },
      },
    } as Partial<AppConfig>);

    const patch = syncLegacyAsrSelectionFields(config, 'batch', {
      modelId: 'local-batch',
      modelPath: 'D:/models/local-batch',
    });

    expect(patch.asr?.providers?.online?.['volcengine-doubao']).toMatchObject({
      apiKey: 'volc-test-key',
      streamingEndpoint: 'wss://custom.example.com/stream',
      streamingResourceId: 'volc.seedasr.sauc.concurrent',
      batchEndpoint: 'https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash',
      batchResourceId: 'volc.bigasr.auc_turbo',
    });
    expect(patch.asr?.selections.live.engine).toBe('online');
    expect(patch.batchModelPath).toBe('D:/models/local-batch');
  });

  it('resolves voice typing scope hotwords and replacements from dictionaryContent when slot is voiceTyping', () => {
    const config = buildAsrConfig({
      dictionaryContent: `
- GlobalHotword
- GlobalMistake -> GlobalFix

projects:
  Voice Typing (id:voice-typing):
    - VTHotword
    - VTMistake -> VTFix
`,
    });

    // 1. voiceTyping slot should include both global and voice typing terms
    const vtRequest = resolveAsrTranscriptionRequest(config, 'voiceTyping');
    expect(vtRequest.hotwords).toContain('GlobalHotword');
    expect(vtRequest.hotwords).toContain('GlobalFix');
    expect(vtRequest.hotwords).toContain('VTHotword');
    expect(vtRequest.hotwords).toContain('VTFix');
    const vtReplacements = vtRequest.postprocessOptions.textReplacementSets[0]?.rules;
    expect(vtReplacements).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ from: 'GlobalMistake', to: 'GlobalFix' }),
        expect.objectContaining({ from: 'VTMistake', to: 'VTFix' }),
      ])
    );

    // 2. live slot should only include global terms
    const liveRequest = resolveAsrTranscriptionRequest(config, 'live');
    expect(liveRequest.hotwords).toContain('GlobalHotword');
    expect(liveRequest.hotwords).not.toContain('VTHotword');
    const liveReplacements = liveRequest.postprocessOptions.textReplacementSets[0]?.rules;
    expect(liveReplacements).toEqual([
      expect.objectContaining({ from: 'GlobalMistake', to: 'GlobalFix' }),
    ]);
  });

  it('resolves online batch request without batchSegmentationMode, vadModel, or punctuationModel even if batch VAD is enabled in config', () => {
    const config = buildAsrConfig({
      batchVadEnabled: true,
      batchVadModelPath: 'C:/models/silero_vad.onnx',
      batchPunctuationModelPath: 'C:/models/punct',
      asr: {
        selections: {
          live: createVolcengineDoubaoSelection('streaming'),
          caption: createVolcengineDoubaoSelection('streaming'),
          voiceTyping: createVolcengineDoubaoSelection('streaming'),
          batch: createVolcengineDoubaoSelection('batch'),
        },
        providers: {
          online: {
            'volcengine-doubao': {
              apiKey: 'test-key',
              batchEndpoint: 'https://openspeech.bytedance.com/api/v3/auc/bigmodel/recognize/flash',
              batchResourceId: 'volc.bigasr.auc_turbo',
            },
          },
        },
      },
    });

    const request = resolveAsrTranscriptionRequest(config, 'batch');
    expect(request.engine).toBe('online');
    const untyped = request as Record<string, unknown>;
    expect(untyped.batchSegmentationMode).toBeUndefined();
    expect(untyped.vadModel).toBeUndefined();
    expect(untyped.punctuationModel).toBeUndefined();
  });

  it('resolves live request with enablePartialDecoding false when liveSentenceOnly is enabled', () => {
    const config = buildAsrConfig({
      liveSentenceOnly: true,
    });
    const request = resolveAsrTranscriptionRequest(config, 'live');
    expect(request.engine).toBe('local');
    if (request.engine === 'local') {
      expect(request.enablePartialDecoding).toBe(false);
    }
  });

  it('resolves live request without enablePartialDecoding false by default', () => {
    const config = buildAsrConfig({
      liveSentenceOnly: false,
    });
    const request = resolveAsrTranscriptionRequest(config, 'live');
    expect(request.engine).toBe('local');
    if (request.engine === 'local') {
      expect(request.enablePartialDecoding).toBeUndefined();
    }
  });

  it('respects explicit enablePartialDecoding override on live requests', () => {
    const config = buildAsrConfig({
      liveSentenceOnly: true,
    });
    const request = resolveAsrTranscriptionRequest(config, 'live', {
      enablePartialDecoding: true,
    });
    expect(request.engine).toBe('local');
    if (request.engine === 'local') {
      expect(request.enablePartialDecoding).toBe(true);
    }
  });
  it('resolves caption and voiceTyping requests with enablePartialDecoding false when liveSentenceOnly is enabled', () => {
    const config = buildAsrConfig({
      liveSentenceOnly: true,
    });
    const captionReq = resolveAsrTranscriptionRequest(config, 'caption');
    const voiceTypingReq = resolveAsrTranscriptionRequest(config, 'voiceTyping');
    expect(captionReq.engine).toBe('local');
    if (captionReq.engine === 'local') {
      expect(captionReq.enablePartialDecoding).toBe(false);
    }
    expect(voiceTypingReq.engine).toBe('local');
    if (voiceTypingReq.engine === 'local') {
      expect(voiceTypingReq.enablePartialDecoding).toBe(false);
    }
  });

  it('resolves distinct languages for live and batch slots from config', () => {
    const config = buildAsrConfig({
      language: 'zh',
      batchLanguage: 'en',
    });

    const liveReq = resolveAsrTranscriptionRequest(config, 'live');
    const batchReq = resolveAsrTranscriptionRequest(config, 'batch');

    expect(liveReq.language).toBe('zh');
    expect(batchReq.language).toBe('en');
  });

  describe('buildModelSelectionPatch', () => {
    const dummyCatalog = {
      modelPathById: {
        'local-live': '/path/to/local-live',
        'local-batch': '/path/to/local-batch',
      },
      models: [
        { id: 'local-live', installPath: '/path/to/local-live' } as any,
        { id: 'local-batch', installPath: '/path/to/local-batch' } as any,
      ],
      dependencyRequestsByModelId: {
        'local-live': [
          {
            modelId: 'vad-model',
            configKey: 'vadModelPath' as const,
            installPath: '/path/to/vad',
            isInstalled: true,
          },
          {
            modelId: 'punct-model',
            configKey: 'punctuationModelPath' as const,
            installPath: '/path/to/punct',
            isInstalled: false,
          },
        ],
      },
    };

    it('clears selection when modelId is empty', () => {
      const config = buildAsrConfig();
      const livePatch = buildModelSelectionPatch(config, 'live', '', dummyCatalog);
      expect(livePatch.streamingModelPath).toBe('');
      expect(livePatch.asr?.selections.live.modelPath).toBe('');
      expect(livePatch.asr?.selections.live.modelId).toBeNull();

      const batchPatch = buildModelSelectionPatch(config, 'batch', '', dummyCatalog);
      expect(batchPatch.batchModelPath).toBe('');
      expect(batchPatch.asr?.selections.batch.modelPath).toBe('');
      expect(batchPatch.asr?.selections.batch.modelId).toBeNull();
    });

    it('handles online provider with submodel', () => {
      const config = buildAsrConfig();
      const livePatch = buildModelSelectionPatch(
        config,
        'live',
        'volcengine-doubao::doubao-pro',
        dummyCatalog
      );
      expect(livePatch.asr?.selections.live.engine).toBe('online');
      expect(livePatch.asr?.selections.live.providerId).toBe('volcengine-doubao');
      expect(livePatch.asr?.selections.live.modelId).toBe('doubao-pro');

      const batchPatch = buildModelSelectionPatch(
        config,
        'batch',
        'volcengine-doubao::doubao-pro',
        dummyCatalog
      );
      expect(batchPatch.asr?.selections.batch.engine).toBe('online');
      expect(batchPatch.asr?.selections.batch.providerId).toBe('volcengine-doubao');
      expect(batchPatch.asr?.selections.batch.modelId).toBe('doubao-pro');
    });

    it('handles online provider without submodel', () => {
      const config = buildAsrConfig();
      const livePatch = buildModelSelectionPatch(config, 'live', 'groq-whisper', dummyCatalog);
      expect(livePatch.asr?.selections.live.engine).toBe('online');
      expect(livePatch.asr?.selections.live.providerId).toBe('groq-whisper');

      const batchPatch = buildModelSelectionPatch(config, 'batch', 'groq-whisper', dummyCatalog);
      expect(batchPatch.asr?.selections.batch.engine).toBe('online');
      expect(batchPatch.asr?.selections.batch.providerId).toBe('groq-whisper');
    });

    it('returns empty patch if local model path cannot be resolved', () => {
      const config = buildAsrConfig();
      const patch = buildModelSelectionPatch(config, 'live', 'unknown-model', dummyCatalog);
      expect(patch).toEqual({});
    });

    it('sets local model and applies installed/uninstalled dependencies', () => {
      const dispatchSpy = vi.spyOn(document, 'dispatchEvent');
      const config = buildAsrConfig({
        liveVadModelPath: '',
        batchVadModelPath: '',
        livePunctuationModelPath: '',
        batchPunctuationModelPath: '',
      });

      const patch = buildModelSelectionPatch(config, 'live', 'local-live', dummyCatalog);
      expect(patch.streamingModelPath).toBe('/path/to/local-live');
      expect(patch.asr?.selections.live.modelId).toBe('local-live');
      // Installed VAD model should be applied to both live and batch
      expect(patch.liveVadModelPath).toBe('/path/to/vad');
      expect(patch.batchVadModelPath).toBe('/path/to/vad');
      // Uninstalled punctuation model should trigger download-background-model event
      expect(dispatchSpy).toHaveBeenCalledWith(
        expect.objectContaining({
          type: 'download-background-model',
          detail: { modelId: 'punct-model' },
        })
      );
      dispatchSpy.mockRestore();
    });
  });

  it('ignores stale unified-hotwords and unified-replacements when dictionaryContent is empty while keeping custom sets', () => {
    const config = buildAsrConfig({
      dictionaryContent: '',
      hotwordSets: [
        {
          id: 'unified-hotwords',
          name: 'Unified Hotwords',
          enabled: true,
          rules: [{ id: 'u-1', text: 'StaleUnifiedWord' }],
        },
        {
          id: 'custom-hw',
          name: 'Custom Hotwords',
          enabled: true,
          rules: [{ id: 'c-1', text: 'CustomWord' }],
        },
      ],
      textReplacementSets: [
        {
          id: 'unified-replacements',
          name: 'Unified Replacements',
          enabled: true,
          ignoreCase: false,
          rules: [{ id: 'u-r1', from: 'stale', to: 'StaleFix' }],
        },
        {
          id: 'custom-rep',
          name: 'Custom Replacements',
          enabled: true,
          ignoreCase: false,
          rules: [{ id: 'c-r1', from: 'foo', to: 'bar' }],
        },
      ],
    });

    const request = resolveAsrTranscriptionRequest(config, 'live');
    expect(request.hotwords).toBe('CustomWord');
    expect(request.postprocessOptions.textReplacementSets.map((s) => s.id)).toEqual(['custom-rep']);
  });

  it('does not drop pipeline customTerms on comment-only dictionaryContent', () => {
    const config = buildAsrConfig({
      dictionaryContent: '# Dictionary comments only\n\nprojects:\n',
      hotwordSets: [],
      textReplacementSets: [],
    });
    const words = asrConfigService.buildHotwordsWithPipeline(config, {
      enabled: true,
      autoPolish: false,
      autoTranslate: false,
      autoSummary: false,
      autoExport: false,
      customTerms: ['ProjectHotword', 'legacy -> ReplacementTerm'],
    });
    expect(words).toBe('ProjectHotword,ReplacementTerm');
  });

  it('uses token boundary when detecting rumble models for batch VAD exemption', () => {
    expect(
      isBatchVadExemptModel({
        type: 'qwen3-asr',
        id: 'sherpa-onnx-rumble-2-flash-int8-2026-12-04',
      })
    ).toBe(false);
    expect(
      isBatchVadExemptModel({
        type: 'qwen3-asr',
        path: 'C:/models/grumble/model.gguf',
      })
    ).toBe(true);
    expect(
      isBatchVadExemptModel({
        type: 'qwen3-asr',
        id: 'grumble-qwen3-asr-0.6B-int8',
      })
    ).toBe(true);
  });
});
