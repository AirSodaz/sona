import { beforeEach, describe, expect, it, vi } from 'vitest';
import { DEFAULT_CONFIG, useConfigStore } from '../../stores/configStore';
import type { AppConfig } from '../../types/config';
import {
  flushConfigPersistence,
  persistConfigImmediately,
  scheduleConfigPersistence,
  setPersistedConfigBaseline,
} from '../configPersistenceService';
import { deleteCredential, setCredentialFields } from '../credentialService';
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
      transcription: { language: 'en', enableItn: false },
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
    expect(latest.hotwordSets?.map((s) => s.id)).toEqual(['custom-hw']);
    expect(latest.textReplacementSets).toEqual([]);

    // Subsequent unrelated change must not resurrect cleared unified sets or trigger full save.
    vi.clearAllMocks();
    await persistConfigImmediately({ theme: 'dark' });
    expect(settingsStore.set).not.toHaveBeenCalled();
    expect(patchDeviceConfig).toHaveBeenCalledWith({ general: { theme: 'dark' } });
  });
});
