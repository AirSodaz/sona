import { beforeEach, describe, expect, it, vi } from 'vitest';
import { DEFAULT_CONFIG, useConfigStore } from '../../stores/configStore';
import type { AppConfig } from '../../types/config';
import {
  applyExternalConfigUpdateToBaseline,
  cancelPendingConfigPersistence,
  flushConfigPersistence,
  mergeExternalConfigPreservingCredentials,
  persistConfigImmediately,
  scheduleConfigPersistence,
  setPersistedConfigBaseline,
} from '../configPersistenceService';
import {
  deleteCredential,
  setCredentialFields,
  stripSecretsFromConfigValue,
} from '../credentialService';
import { settingsStore } from '../storageService';
import { patchDeviceConfig, patchPortableConfig } from '../tauri/app';
import { emit } from '../tauri/platform/events';

vi.mock('../storageService', () => ({
  STORE_KEY_CONFIG: 'config',
  settingsStore: {
    set: vi.fn().mockResolvedValue(undefined),
    notifyExternalUpdate: vi.fn().mockResolvedValue(undefined),
  },
}));

vi.mock('../tauri/platform/events', () => ({
  emit: vi.fn().mockResolvedValue(undefined),
}));

vi.mock('../tauri/app', () => ({
  patchDeviceConfig: vi.fn().mockResolvedValue({}),
  patchPortableConfig: vi.fn().mockResolvedValue({}),
}));

vi.mock('../credentialService', async () => {
  const actual =
    await vi.importActual<typeof import('../credentialService')>('../credentialService');
  return {
    ...actual,
    setCredentialFields: vi.fn().mockResolvedValue({
      entityId: 'credential:llm_provider:open_ai',
      category: 'llm_provider',
      targetId: 'open_ai',
      configured: true,
      fieldKeys: ['apiKey'],
      updatedAtMs: 1,
    }),
    deleteCredential: vi.fn().mockResolvedValue(undefined),
  };
});

describe('configPersistenceService', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    setPersistedConfigBaseline(null);
    useConfigStore.getState().setConfig({ ...DEFAULT_CONFIG });
  });

  it('flushes pending config changes immediately on flushConfigPersistence without baseline', async () => {
    const updatedConfig = { ...DEFAULT_CONFIG, language: 'zh' };
    scheduleConfigPersistence(updatedConfig);

    await flushConfigPersistence();

    expect(settingsStore.set).toHaveBeenCalledWith('config', updatedConfig);
    expect(patchDeviceConfig).not.toHaveBeenCalled();
    expect(patchPortableConfig).not.toHaveBeenCalled();
    expect(emit).toHaveBeenCalledWith('asr-config-updated');
  });

  it('no-ops when there is no pending config to flush', async () => {
    await flushConfigPersistence();
    expect(settingsStore.set).not.toHaveBeenCalled();
  });

  it('updates config store and persists immediately on persistConfigImmediately without baseline', async () => {
    await persistConfigImmediately({ language: 'ja' });

    expect(useConfigStore.getState().config.language).toBe('ja');
    expect(settingsStore.set).toHaveBeenCalledWith(
      'config',
      expect.objectContaining({ language: 'ja' })
    );
    expect(emit).toHaveBeenCalledWith('asr-config-updated');
  });

  it('routes device-only changes strictly through patchDeviceConfig', async () => {
    const base: AppConfig = { ...DEFAULT_CONFIG };
    useConfigStore.getState().setConfig(base);
    setPersistedConfigBaseline(base);

    await persistConfigImmediately({ theme: 'dark', language: 'en', enableITN: false });

    expect(patchDeviceConfig).toHaveBeenCalledTimes(1);
    expect(patchDeviceConfig).toHaveBeenCalledWith({
      general: { theme: 'dark' },
      transcription: { language: 'en', enableITN: false },
    });
    expect(patchPortableConfig).not.toHaveBeenCalled();
    expect(setCredentialFields).not.toHaveBeenCalled();
    expect(settingsStore.set).not.toHaveBeenCalled();
    expect(settingsStore.notifyExternalUpdate).toHaveBeenCalledWith(
      'config',
      expect.objectContaining({ theme: 'dark', language: 'en' })
    );
    expect(emit).toHaveBeenCalledWith('asr-config-updated');
  });

  it('routes portable-only changes strictly through patchPortableConfig', async () => {
    const base: AppConfig = { ...DEFAULT_CONFIG };
    useConfigStore.getState().setConfig(base);
    setPersistedConfigBaseline(base);

    await persistConfigImmediately({ summaryEnabled: false, polishPresetId: 'meeting' });

    expect(patchPortableConfig).toHaveBeenCalledTimes(1);
    expect(patchPortableConfig).toHaveBeenCalledWith({
      textProcessing: {
        summaryEnabled: false,
        polishPresetId: 'meeting',
      },
    });
    expect(patchDeviceConfig).not.toHaveBeenCalled();
    expect(setCredentialFields).not.toHaveBeenCalled();
    expect(settingsStore.set).not.toHaveBeenCalled();
    expect(emit).toHaveBeenCalledWith('asr-config-updated');
  });

  it('routes credential-only set and delete changes exclusively through credentialService', async () => {
    const base: AppConfig = {
      ...DEFAULT_CONFIG,
      httpServerApiKey: 'old-server-key',
      llmSettings: {
        activeProvider: 'open_ai',
        providers: {
          open_ai: { apiKey: '', apiHost: 'https://api.openai.com/v1' },
        },
        models: {},
        selections: {},
        customProviders: {},
        modelOrder: [],
      },
    };
    useConfigStore.getState().setConfig(base);
    setPersistedConfigBaseline(base);

    // Update LLM provider API key and clear HTTP server API key without changing portable/device fields
    await persistConfigImmediately({
      httpServerApiKey: '',
      llmSettings: {
        ...base.llmSettings!,
        providers: {
          open_ai: { apiKey: 'sk-live-secret', apiHost: 'https://api.openai.com/v1' },
        },
      },
    });

    expect(setCredentialFields).toHaveBeenCalledTimes(1);
    expect(setCredentialFields).toHaveBeenCalledWith('llm_provider', 'open_ai', {
      apiKey: 'sk-live-secret',
    });
    expect(deleteCredential).toHaveBeenCalledTimes(1);
    expect(deleteCredential).toHaveBeenCalledWith('http_api_server::default');
    expect(patchPortableConfig).not.toHaveBeenCalled();
    expect(patchDeviceConfig).not.toHaveBeenCalled();
    expect(settingsStore.set).not.toHaveBeenCalled();
  });

  it('splits combined llmSettings changes into credential, portable catalog, and device engineSelections', async () => {
    const base: AppConfig = {
      ...DEFAULT_CONFIG,
      llmSettings: {
        activeProvider: 'open_ai',
        providers: {
          open_ai: { apiKey: 'sk-old', apiHost: 'https://api.openai.com/v1' },
        },
        models: {},
        selections: {},
        customProviders: {},
        modelOrder: [],
      },
    };
    useConfigStore.getState().setConfig(base);
    setPersistedConfigBaseline(base);

    await persistConfigImmediately({
      llmSettings: {
        ...base.llmSettings!,
        activeProvider: 'deep_seek',
        providers: {
          open_ai: { apiKey: 'sk-new', apiHost: 'https://custom.openai.proxy/v1' },
        },
      },
    });

    expect(setCredentialFields).toHaveBeenCalledWith('llm_provider', 'open_ai', {
      apiKey: 'sk-new',
    });
    expect(patchDeviceConfig).toHaveBeenCalledWith({
      engineSelections: {
        llmActiveProvider: 'deep_seek',
      },
    });
    expect(patchPortableConfig).toHaveBeenCalledWith({
      llmCatalog: expect.objectContaining({
        providers: {
          open_ai: { apiHost: 'https://custom.openai.proxy/v1' },
        },
      }),
    });
    // Verify no plaintext secret slipped into portable patch
    const portableArg = vi.mocked(patchPortableConfig).mock.calls[0]?.[0];
    expect(JSON.stringify(portableArg)).not.toContain('sk-new');
    expect(settingsStore.set).not.toHaveBeenCalled();
  });

  it('falls back to full settingsStore.set when Library fields change', async () => {
    const base: AppConfig = {
      ...DEFAULT_CONFIG,
      polishCustomPresets: [{ id: 'preset-1', name: 'Work', context: 'Old context' }],
    };
    useConfigStore.getState().setConfig(base);
    setPersistedConfigBaseline(base);

    await persistConfigImmediately({
      polishCustomPresets: [{ id: 'preset-1', name: 'Work', context: 'Updated context' }],
    });

    expect(settingsStore.set).toHaveBeenCalledWith(
      'config',
      expect.objectContaining({
        polishCustomPresets: [{ id: 'preset-1', name: 'Work', context: 'Updated context' }],
      })
    );
    expect(patchPortableConfig).not.toHaveBeenCalled();
    expect(patchDeviceConfig).not.toHaveBeenCalled();
    expect(setCredentialFields).not.toHaveBeenCalled();
  });

  it('emits granular localModels and desktop patches containing only changed fields', async () => {
    const base: AppConfig = {
      ...DEFAULT_CONFIG,
      captionWindowWidth: 800,
      captionFontSize: 24,
      streamingModelPath: 'C:/models/old-stream',
      batchModelPath: 'C:/models/old-batch',
    };
    useConfigStore.getState().setConfig(base);
    setPersistedConfigBaseline(base);

    await persistConfigImmediately({
      captionWindowWidth: 960,
      streamingModelPath: 'C:/models/new-stream',
    });

    expect(patchDeviceConfig).toHaveBeenCalledTimes(1);
    expect(patchDeviceConfig).toHaveBeenCalledWith({
      localModels: { streamingModelPath: 'C:/models/new-stream' },
      desktop: { captionWindowWidth: 960 },
    });
    expect(patchPortableConfig).not.toHaveBeenCalled();
  });

  it('syncs unified-hotwords and unified-replacements in Zustand when dictionaryContent changes', async () => {
    const base: AppConfig = {
      ...DEFAULT_CONFIG,
      dictionaryContent: '- OldWord\n- old -> Old',
      hotwordSets: [
        {
          id: 'unified-hotwords',
          name: 'Unified Hotwords',
          enabled: true,
          rules: [{ id: 'old-hw', text: 'OldWord' }],
        },
        {
          id: 'custom-hw',
          name: 'Custom Hotwords',
          enabled: true,
          rules: [{ id: 'c-1', text: 'CustomTerm' }],
        },
      ],
      textReplacementSets: [
        {
          id: 'unified-replacements',
          name: 'Unified Replacements',
          enabled: true,
          ignoreCase: false,
          rules: [{ id: 'old-rep', from: 'old', to: 'Old' }],
        },
      ],
    };
    useConfigStore.getState().setConfig(base);
    setPersistedConfigBaseline(base);

    await persistConfigImmediately({
      dictionaryContent: '',
    });

    expect(patchPortableConfig).toHaveBeenCalledWith({ dictionaryContent: '' });
    const latest = useConfigStore.getState().config;
    expect(latest.dictionaryContent).toBe('');
    expect(latest.hotwordSets?.map((s) => s.id)).toEqual(['unified-hotwords', 'custom-hw']);
    expect(latest.hotwordSets?.find((s) => s.id === 'unified-hotwords')?.rules).toEqual([]);
    expect(latest.textReplacementSets?.map((s) => s.id)).toEqual(['unified-replacements']);
    expect(latest.textReplacementSets?.[0]?.rules).toEqual([]);

    // Subsequent unrelated change must not resurrect cleared unified sets or trigger full save.
    vi.clearAllMocks();
    await persistConfigImmediately({ theme: 'dark' });
    expect(settingsStore.set).not.toHaveBeenCalled();
    expect(patchDeviceConfig).toHaveBeenCalledWith({ general: { theme: 'dark' } });
  });

  it('preserves maxOutputTokens, tokenLimitKey, and uses enableITN key in patches', async () => {
    const base: AppConfig = {
      ...DEFAULT_CONFIG,
      enableITN: true,
      llmSettings: {
        ...DEFAULT_CONFIG.llmSettings,
        providers: {
          open_ai: { apiKey: '', tokenLimitKey: 'max_completion_tokens' } as never,
        },
        models: {
          m1: {
            id: 'm1',
            provider: 'open_ai',
            model: 'gpt-4o',
            maxOutputTokens: 2048,
            apiKey: 'sk-keep',
          } as never,
        },
      } as AppConfig['llmSettings'],
    };
    useConfigStore.getState().setConfig(base);
    setPersistedConfigBaseline(base);

    await persistConfigImmediately({
      enableITN: false,
      llmSettings: {
        ...base.llmSettings,
        providers: {
          open_ai: { apiKey: '', tokenLimitKey: 'max_output_tokens' } as never,
        },
        models: {
          m1: {
            id: 'm1',
            provider: 'open_ai',
            model: 'gpt-4o',
            maxOutputTokens: 4096,
            apiKey: 'sk-keep',
          } as never,
        },
      } as AppConfig['llmSettings'],
    });

    expect(patchPortableConfig).toHaveBeenCalledWith(
      expect.objectContaining({
        llmCatalog: expect.objectContaining({
          providers: { open_ai: { tokenLimitKey: 'max_output_tokens' } },
          models: { m1: { id: 'm1', provider: 'open_ai', model: 'gpt-4o', maxOutputTokens: 4096 } },
        }),
      })
    );
    expect(patchDeviceConfig).toHaveBeenCalledWith({
      transcription: { enableITN: false },
    });
  });

  it('does not delete credentials after applying stripped external baseline update', async () => {
    const current: AppConfig = {
      ...DEFAULT_CONFIG,
      httpServerApiKey: 'http-secret',
      llmSettings: {
        ...DEFAULT_CONFIG.llmSettings,
        providers: {
          open_ai: { apiKey: 'sk-openai' } as never,
        },
      } as AppConfig['llmSettings'],
    };
    useConfigStore.getState().setConfig(current);
    setPersistedConfigBaseline(current);

    const merged = mergeExternalConfigPreservingCredentials(current, {
      theme: 'light',
      httpServerApiKey: '',
      llmSettings: {
        ...DEFAULT_CONFIG.llmSettings,
        providers: {
          open_ai: {} as never,
        },
      } as AppConfig['llmSettings'],
    });
    applyExternalConfigUpdateToBaseline(merged);
    useConfigStore.getState().setConfig(merged);

    vi.clearAllMocks();
    await persistConfigImmediately({ appLanguage: 'en' });
    expect(deleteCredential).not.toHaveBeenCalled();
    expect(patchDeviceConfig).toHaveBeenCalledWith({ general: { appLanguage: 'en' } });
  });

  it('keeps credential-bearing current-only providers and drops secret-less ones', () => {
    const current = {
      ...DEFAULT_CONFIG,
      llmSettings: {
        ...DEFAULT_CONFIG.llmSettings,
        providers: {
          open_ai: { apiKey: 'sk-openai', apiHost: 'https://api.openai.com/v1' },
          secret_ai: { apiKey: 'sk-secret', apiHost: 'https://secret.example.com' },
          plain_ai: { apiHost: 'https://plain.example.com' },
        },
        models: {
          m1: { id: 'm1', provider: 'open_ai', model: 'gpt-4o', apiKey: 'sk-model' },
        },
      },
    } as unknown as AppConfig;

    const merged = mergeExternalConfigPreservingCredentials(current, {
      llmSettings: {
        ...DEFAULT_CONFIG.llmSettings,
        providers: {
          open_ai: { apiHost: 'https://api.openai.com/v1' },
        },
        models: {},
      },
    } as unknown as Partial<AppConfig>);

    const llm = merged.llmSettings as unknown as {
      providers: Record<string, Record<string, unknown>>;
      models: Record<string, Record<string, unknown>>;
    };
    const providers = llm.providers;
    // Blank credential field per entry is still filled from the current config.
    expect(providers.open_ai.apiKey).toBe('sk-openai');
    // A credential-bearing provider the incoming snapshot dropped keeps its secret.
    expect(providers.secret_ai).toEqual({
      apiKey: 'sk-secret',
      apiHost: 'https://secret.example.com',
    });
    // A secret-less provider the incoming snapshot dropped stays dropped.
    expect(providers.plain_ai).toBeUndefined();
    // Same rule for models.
    expect(llm.models.m1.apiKey).toBe('sk-model');
  });

  it('does not resurrect a dropped provider whose only secret is whitespace', () => {
    const current = {
      ...DEFAULT_CONFIG,
      llmSettings: {
        ...DEFAULT_CONFIG.llmSettings,
        providers: {
          blank_ai: { apiKey: '   ', apiHost: 'https://blank.example.com' },
        },
      },
    } as unknown as AppConfig;

    const merged = mergeExternalConfigPreservingCredentials(current, {
      llmSettings: {
        ...DEFAULT_CONFIG.llmSettings,
        providers: {},
      },
    } as unknown as Partial<AppConfig>);

    const llm = merged.llmSettings as unknown as {
      providers: Record<string, Record<string, unknown>>;
    };
    expect(llm.providers.blank_ai).toBeUndefined();
  });

  it('emits asr-config-updated even when the diff is empty', async () => {
    const base: AppConfig = { ...DEFAULT_CONFIG };
    useConfigStore.getState().setConfig(base);
    setPersistedConfigBaseline(base);

    scheduleConfigPersistence({ ...base });
    await flushConfigPersistence();

    expect(settingsStore.set).not.toHaveBeenCalled();
    expect(patchDeviceConfig).not.toHaveBeenCalled();
    expect(patchPortableConfig).not.toHaveBeenCalled();
    expect(setCredentialFields).not.toHaveBeenCalled();
    expect(emit).toHaveBeenCalledWith('asr-config-updated');
  });

  it('serializes concurrent flushConfigPersistence calls and records baseline after null-baseline save', async () => {
    let releaseFirstSave: (() => void) | undefined;
    vi.mocked(settingsStore.set).mockImplementationOnce(
      () =>
        new Promise<void>((resolve) => {
          releaseFirstSave = resolve;
        })
    );

    const first = { ...DEFAULT_CONFIG, theme: 'light' as const };
    const second = { ...DEFAULT_CONFIG, theme: 'dark' as const };
    scheduleConfigPersistence(first);
    const flushOne = flushConfigPersistence();

    scheduleConfigPersistence(second);
    const flushTwo = flushConfigPersistence();

    releaseFirstSave?.();
    await Promise.all([flushOne, flushTwo]);

    expect(settingsStore.set).toHaveBeenCalledTimes(1);
    expect(patchDeviceConfig).toHaveBeenCalledWith({ general: { theme: 'dark' } });
  });

  it('preserves provider/model/asr entries whose ids contain credential keywords while stripping inner secrets', () => {
    const stripped = stripSecretsFromConfigValue({
      httpServerApiKey: 'top-secret',
      networkProxy: { mode: 'custom', password: 'proxy-password' },
      llmSettings: {
        providers: {
          'token-provider': { apiHost: 'https://example.com', apiKey: 'sk-provider' },
        },
        customProviders: {
          'my-secret-llm': {
            id: 'my-secret-llm',
            name: 'My Secret LLM',
            apiKey: 'sk-custom',
          },
        },
        models: {
          'openai-tiktoken': { provider: 'openai', model: 'gpt-4o', apiKey: 'sk-model' },
        },
      },
      asr: {
        providers: {
          online: {
            'token-asr': { model: 'fast-asr', apiKey: 'sk-asr' },
          },
        },
      },
    }) as Record<string, any>;

    expect(stripped.httpServerApiKey).toBeUndefined();
    expect(stripped.networkProxy.password).toBe('proxy-password');
    expect(stripped.llmSettings.providers['token-provider']).toEqual({
      apiHost: 'https://example.com',
    });
    expect(stripped.llmSettings.customProviders['my-secret-llm']).toEqual({
      id: 'my-secret-llm',
      name: 'My Secret LLM',
    });
    expect(stripped.llmSettings.models['openai-tiktoken']).toEqual({
      provider: 'openai',
      model: 'gpt-4o',
    });
    expect(stripped.asr.providers.online['token-asr']).toEqual({ model: 'fast-asr' });
  });

  it('extracts and preserves customProviders credentials on diff save and external merge', async () => {
    const base: AppConfig = { ...DEFAULT_CONFIG };
    useConfigStore.getState().setConfig(base);
    setPersistedConfigBaseline(base);

    await persistConfigImmediately({
      llmSettings: {
        ...base.llmSettings,
        customProviders: {
          'custom-1': {
            id: 'custom-1',
            name: 'Custom One',
            strategy: 'openai_compatible',
            createdAt: '2026-01-01T00:00:00Z',
            apiHost: 'https://custom.example.com',
            apiKey: 'sk-custom-one',
          },
        },
      } as any,
    });

    expect(setCredentialFields).toHaveBeenCalledWith('llm_provider', 'custom-1', {
      apiKey: 'sk-custom-one',
    });

    const current = {
      ...DEFAULT_CONFIG,
      llmSettings: {
        ...DEFAULT_CONFIG.llmSettings,
        customProviders: {
          'custom-1': {
            id: 'custom-1',
            name: 'Custom One',
            apiKey: 'sk-custom-one',
          },
        },
      },
    } as unknown as AppConfig;

    const merged = mergeExternalConfigPreservingCredentials(current, {
      llmSettings: {
        ...DEFAULT_CONFIG.llmSettings,
        customProviders: {
          'custom-1': {
            id: 'custom-1',
            name: 'Custom One Renamed',
          },
        },
      },
    } as unknown as Partial<AppConfig>);

    const llm = merged.llmSettings as unknown as {
      customProviders: Record<string, Record<string, unknown>>;
    };
    expect(llm.customProviders['custom-1'].name).toBe('Custom One Renamed');
    expect(llm.customProviders['custom-1'].apiKey).toBe('sk-custom-one');
  });

  it('cancels pending scheduled persistence and drains tail edits even after a prior failure', async () => {
    vi.useFakeTimers();
    try {
      scheduleConfigPersistence({ ...DEFAULT_CONFIG, language: 'fr' });
      cancelPendingConfigPersistence();
      await vi.advanceTimersByTimeAsync(1_000);
      expect(settingsStore.set).not.toHaveBeenCalled();

      let releaseFirst!: () => void;
      vi.mocked(settingsStore.set)
        .mockImplementationOnce(
          () =>
            new Promise<void>((resolve) => {
              releaseFirst = resolve;
            })
        )
        .mockResolvedValueOnce(undefined);

      scheduleConfigPersistence({ ...DEFAULT_CONFIG, language: 'es' });
      const firstFlush = flushConfigPersistence();
      scheduleConfigPersistence({ ...DEFAULT_CONFIG, language: 'de' });
      releaseFirst();
      await firstFlush;

      expect(settingsStore.set).toHaveBeenCalledTimes(1);
      expect(settingsStore.set).toHaveBeenCalledWith(
        'config',
        expect.objectContaining({ language: 'es' })
      );
      expect(patchDeviceConfig).toHaveBeenCalledWith({
        transcription: { language: 'de' },
      });

      // Recovery after prior rejection: next flush still runs cleanly.
      vi.mocked(patchDeviceConfig).mockRejectedValueOnce(new Error('disk full'));
      scheduleConfigPersistence({ ...DEFAULT_CONFIG, language: 'ko' });
      await expect(flushConfigPersistence()).rejects.toThrow('disk full');

      vi.mocked(patchDeviceConfig).mockResolvedValueOnce({} as never);
      scheduleConfigPersistence({ ...DEFAULT_CONFIG, language: 'it' });
      await flushConfigPersistence();
      expect(patchDeviceConfig).toHaveBeenLastCalledWith({
        transcription: { language: 'it' },
      });
    } finally {
      cancelPendingConfigPersistence();
      vi.useRealTimers();
    }
  });

  it('replaceConfig clears removed secrets instead of merging stale secret keys', () => {
    useConfigStore.getState().setConfig({
      ...DEFAULT_CONFIG,
      httpServerApiKey: 'http-secret',
    });
    expect(useConfigStore.getState().config.httpServerApiKey).toBe('http-secret');

    useConfigStore.getState().replaceConfig({
      ...DEFAULT_CONFIG,
      language: 'en',
    });
    expect(useConfigStore.getState().config.httpServerApiKey).toBe('');
  });

  it('serializes concurrent persistConfigImmediately calls, rolls back failures to baseline, and skips echo scheduling', async () => {
    vi.useFakeTimers();
    try {
      const base: AppConfig = {
        ...DEFAULT_CONFIG,
        keepLiveAsrResident: true,
        gameModeEnabled: false,
      };
      useConfigStore.getState().setConfig(base);
      setPersistedConfigBaseline(base);
      vi.mocked(patchDeviceConfig).mockClear();

      // T1 fails (`keepLiveAsrResident: false`), T2 succeeds (`gameModeEnabled: true`).
      // T2 must NOT replay T1's failed field, and T1 must roll back cleanly to `true`.
      vi.mocked(patchDeviceConfig)
        .mockRejectedValueOnce(new Error('t1 write failed'))
        .mockResolvedValueOnce({} as never);

      const t1 = persistConfigImmediately({ keepLiveAsrResident: false });
      const t2 = persistConfigImmediately({ gameModeEnabled: true });

      await expect(t1).rejects.toThrow('t1 write failed');
      await expect(t2).resolves.toBeUndefined();

      expect(patchDeviceConfig).toHaveBeenCalledTimes(2);
      expect(patchDeviceConfig).toHaveBeenNthCalledWith(1, {
        desktop: { keepLiveAsrResident: false },
      });
      expect(patchDeviceConfig).toHaveBeenNthCalledWith(2, {
        desktop: { gameModeEnabled: true },
      });
      expect(useConfigStore.getState().config.keepLiveAsrResident).toBe(true);
      expect(useConfigStore.getState().config.gameModeEnabled).toBe(true);

      // Echo from React effect with the same config reference must not arm a 500ms flush.
      scheduleConfigPersistence(useConfigStore.getState().config);
      await vi.advanceTimersByTimeAsync(1_000);
      expect(patchDeviceConfig).toHaveBeenCalledTimes(2);
    } finally {
      cancelPendingConfigPersistence();
      vi.useRealTimers();
    }
  });

  it('preserves unrelated pending debounced edits when persistConfigImmediately fails', async () => {
    vi.useFakeTimers();
    try {
      const base: AppConfig = {
        ...DEFAULT_CONFIG,
        keepLiveAsrResident: true,
        gameModeProcessList: '',
      };
      useConfigStore.getState().setConfig(base);
      setPersistedConfigBaseline(base);
      vi.mocked(patchDeviceConfig).mockClear();

      // User edits gameModeProcessList via debounced path (timer not fired yet).
      const edited: AppConfig = { ...base, gameModeProcessList: 'cs2.exe' };
      useConfigStore.getState().setConfig(edited);
      scheduleConfigPersistence(edited);

      // Immediate toggle merges the debounced edit, then fails.
      vi.mocked(patchDeviceConfig)
        .mockRejectedValueOnce(new Error('immediate failed'))
        .mockResolvedValueOnce({} as never);

      await expect(persistConfigImmediately({ keepLiveAsrResident: false })).rejects.toThrow(
        'immediate failed'
      );

      // Failed immediate field rolls back, while the unrelated debounced edit stays in store.
      expect(useConfigStore.getState().config.keepLiveAsrResident).toBe(true);
      expect(useConfigStore.getState().config.gameModeProcessList).toBe('cs2.exe');

      // Re-armed debounced flush must persist ONLY the surviving dirty field.
      await vi.advanceTimersByTimeAsync(500);
      expect(patchDeviceConfig).toHaveBeenCalledTimes(2);
      expect(patchDeviceConfig).toHaveBeenNthCalledWith(2, {
        desktop: { gameModeProcessList: 'cs2.exe' },
      });
    } finally {
      cancelPendingConfigPersistence();
      vi.useRealTimers();
    }
  });

  it('sanitizes failed fields from a concurrent debounced snapshot scheduled mid-flush', async () => {
    vi.useFakeTimers();
    try {
      const base: AppConfig = {
        ...DEFAULT_CONFIG,
        keepLiveAsrResident: true,
        gameModeProcessList: '',
      };
      useConfigStore.getState().setConfig(base);
      setPersistedConfigBaseline(base);
      vi.mocked(patchDeviceConfig).mockClear();

      let rejectFirst!: (reason?: unknown) => void;
      vi.mocked(patchDeviceConfig)
        .mockImplementationOnce(
          () =>
            new Promise((_resolve, reject) => {
              rejectFirst = reject;
            })
        )
        .mockResolvedValueOnce({} as never);

      const t1 = persistConfigImmediately({ keepLiveAsrResident: false });
      await Promise.resolve();

      // While t1 is in flight, a debounced edit captures `keepLiveAsrResident: false`.
      const duringFlush: AppConfig = {
        ...useConfigStore.getState().config,
        gameModeProcessList: 'eldenring.exe',
      };
      useConfigStore.getState().setConfig(duringFlush);
      scheduleConfigPersistence(duringFlush);

      rejectFirst(new Error('t1 failed'));
      await expect(t1).rejects.toThrow('t1 failed');

      // UI rolls back `keepLiveAsrResident` to true, and React effect echo is skipped.
      expect(useConfigStore.getState().config.keepLiveAsrResident).toBe(true);
      scheduleConfigPersistence(useConfigStore.getState().config);

      // When the concurrent debounced timer fires, it must NOT replay `keepLiveAsrResident: false`.
      await vi.advanceTimersByTimeAsync(500);
      expect(patchDeviceConfig).toHaveBeenCalledTimes(2);
      expect(patchDeviceConfig).toHaveBeenNthCalledWith(2, {
        desktop: { gameModeProcessList: 'eldenring.exe' },
      });
    } finally {
      cancelPendingConfigPersistence();
      vi.useRealTimers();
    }
  });
});
