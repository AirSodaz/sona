import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { persistConfigImmediately } from '../../../services/configPersistenceService';
import { getModelMemorySnapshot } from '../../../services/tauri/app';
import { purgeLocalModelCache } from '../../../services/tauri/llm';
import { useConfigStore } from '../../../stores/configStore';
import type { ModelMemoryPurgeResult, ModelMemorySnapshot } from '../../../types/runtime';
import { formatLocalModelPoolSummary, LocalModelMemoryModal } from '../LocalModelMemoryModal';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) => {
      const template = (options?.defaultValue as string) || key;
      if (!options) return template;
      return template.replace(/\{\{(\w+)\}\}/g, (_, k: string) =>
        options[k] !== undefined ? String(options[k]) : `{{${k}}}`
      );
    },
  }),
}));

vi.mock('../../../services/configPersistenceService', () => ({
  persistConfigImmediately: vi.fn(async (patch: Record<string, unknown>) => {
    useConfigStore.setState((state) => ({
      config: { ...state.config, ...patch },
    }));
  }),
}));

vi.mock('../../../services/tauri/app', () => ({
  getModelMemorySnapshot: vi.fn(),
}));

const preparedListeners = vi.hoisted(() => new Set<() => void>());

vi.mock('../../../services/transcriptionService', () => ({
  onLiveAsrPrepared: (listener: () => void) => {
    preparedListeners.add(listener);
    return () => {
      preparedListeners.delete(listener);
    };
  },
}));

vi.mock('../../../services/tauri/llm', () => ({
  purgeLocalModelCache: vi.fn(),
}));

const initialSnapshot: ModelMemorySnapshot = {
  sampledAtMs: 1_700_000_000_000,
  process: {
    residentWorkingSetMb: 2400,
    privateCommitMb: 1900,
    processVramMb: 3200,
    processVramSharedMb: 0,
    vramSource: 'dxgi',
    vramScope: 'process',
    deviceGlobalVramMb: null,
    gpuAdapters: [],
  },
  loadedModels: [
    {
      id: 'asr_offline:live-sensevoice',
      family: 'asr_streaming',
      displayName: 'SenseVoice Live',
      modelPath: 'C:/models/sensevoice',
      executionProvider: 'cuda',
      usesMmap: false,
      fileSizeMb: 400,
      ramDeltaMb: 300,
      vramDeltaMb: 800,
      estimatedRamMb: 300,
      estimatedVramMb: 800,
      attributionConfidence: 'exact_delta',
      activeLeases: 1,
      loadedAtMs: 1_700_000_000_000,
      lastUsedAtMs: 1_700_000_000_000,
    },
    {
      id: 'llama_asr:qwen3-asr',
      family: 'asr_batch',
      displayName: 'Qwen3-ASR Batch',
      modelPath: 'C:/models/qwen3-asr.gguf',
      executionProvider: 'vulkan',
      usesMmap: true,
      fileSizeMb: 1600,
      ramDeltaMb: 256,
      vramDeltaMb: 1800,
      estimatedRamMb: 256,
      estimatedVramMb: 1800,
      attributionConfidence: 'calibrated_estimate',
      activeLeases: 0,
      loadedAtMs: 1_700_000_000_000,
      lastUsedAtMs: 1_700_000_000_000,
    },
  ],
};

describe('LocalModelMemoryModal', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useConfigStore.setState((state) => ({
      config: {
        ...state.config,
        localModelReleaseMode: 'standard',
        keepLiveAsrResident: true,
        gameModeEnabled: false,
        gameModeProcessList: '',
      },
    }));
    vi.mocked(getModelMemorySnapshot).mockResolvedValue(initialSnapshot);
  });

  it('loads memory snapshot on open and renders lease counts uniformly', async () => {
    const onClose = vi.fn();
    render(<LocalModelMemoryModal isOpen={true} onClose={onClose} />);

    await waitFor(() => {
      expect(getModelMemorySnapshot).toHaveBeenCalledTimes(1);
    });

    expect(await screen.findByText('SenseVoice Live')).toBeTruthy();
    expect(screen.getByText('In use (1)')).toBeTruthy();
    expect(screen.getByText('Qwen3-ASR Batch')).toBeTruthy();
    expect(screen.getByText('Idle')).toBeTruthy();

    const closeButtons = screen.getAllByRole('button', { name: 'Close' });
    expect(closeButtons).toHaveLength(2);
    fireEvent.click(closeButtons[1]);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('updates release mode, live residency, and game mode settings in config store', async () => {
    render(<LocalModelMemoryModal isOpen={true} onClose={vi.fn()} />);
    await waitFor(() => expect(getModelMemorySnapshot).toHaveBeenCalledTimes(1));

    const liveResidentSwitch = screen.getByRole('switch', {
      name: 'Keep Live Recording Model Resident',
    });
    expect(liveResidentSwitch.getAttribute('aria-checked')).toBe('true');
    fireEvent.click(liveResidentSwitch);
    await waitFor(() => {
      expect(persistConfigImmediately).toHaveBeenCalledWith({ keepLiveAsrResident: false });
    });
    expect(useConfigStore.getState().config.keepLiveAsrResident).toBe(false);
    await waitFor(
      () => {
        expect(getModelMemorySnapshot).toHaveBeenCalledTimes(2);
      },
      { timeout: 1500 }
    );

    const gameSwitch = screen.getByRole('switch', { name: 'Game Mode (Auto Release)' });
    fireEvent.click(gameSwitch);
    await waitFor(() => {
      expect(persistConfigImmediately).toHaveBeenCalledWith({ gameModeEnabled: true });
    });
    expect(useConfigStore.getState().config.gameModeEnabled).toBe(true);

    const processInput = screen.getByPlaceholderText('eldenring.exe, cs2.exe, cyberpunk2077.exe');
    fireEvent.change(processInput, { target: { value: 'cs2.exe' } });
    expect(useConfigStore.getState().config.gameModeProcessList).toBe('cs2.exe');
  });

  it('purges idle local models and renders updated snapshot and eviction summary', async () => {
    const purgeResult: ModelMemoryPurgeResult = {
      evictedModelCount: 1,
      evictedModels: [
        {
          id: 'llama_asr:qwen3-asr',
          family: 'asr_batch',
          displayName: 'Qwen3-ASR Batch',
          estimatedRamMb: 256,
          estimatedVramMb: 1800,
        },
      ],
      estimatedFreedRamMb: 256,
      estimatedFreedVramMb: 1800,
      before: initialSnapshot.process,
      after: {
        ...initialSnapshot.process,
        residentWorkingSetMb: 2100,
        processVramMb: 1400,
      },
      snapshot: {
        ...initialSnapshot,
        process: {
          ...initialSnapshot.process,
          residentWorkingSetMb: 2100,
          processVramMb: 1400,
        },
        loadedModels: initialSnapshot.loadedModels ? [initialSnapshot.loadedModels[0]] : [],
      },
    };
    vi.mocked(purgeLocalModelCache).mockResolvedValue(purgeResult);

    render(<LocalModelMemoryModal isOpen={true} onClose={vi.fn()} />);
    await screen.findByText('Qwen3-ASR Batch');

    fireEvent.click(screen.getByRole('button', { name: 'Purge Now' }));

    await waitFor(() => {
      expect(purgeLocalModelCache).toHaveBeenCalledTimes(1);
    });
    expect(
      await screen.findByText(
        'Unloaded 1 idle local model(s) (est. RAM 256.0 MB / VRAM 1800.0 MB).'
      )
    ).toBeTruthy();
    expect(screen.queryByText('Qwen3-ASR Batch')).toBeNull();
    expect(screen.getByText('SenseVoice Live')).toBeTruthy();

    // Clicking Refresh clears stale purge summary and fetches a fresh snapshot.
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
    await waitFor(() => {
      expect(getModelMemorySnapshot).toHaveBeenCalledTimes(2);
    });
    expect(
      screen.queryByText('Unloaded 1 idle local model(s) (est. RAM 256.0 MB / VRAM 1800.0 MB).')
    ).toBeNull();
  });

  it('refreshes memory snapshot automatically when switching release mode to immediate', async () => {
    render(<LocalModelMemoryModal isOpen={true} onClose={vi.fn()} />);
    await waitFor(() => {
      expect(getModelMemorySnapshot).toHaveBeenCalledTimes(1);
    });

    fireEvent.click(screen.getByRole('button', { name: 'VRAM Release Mode' }));
    fireEvent.click(await screen.findByText('Immediate (Release when task ends)'));

    await waitFor(() => {
      expect(persistConfigImmediately).toHaveBeenCalledWith({
        localModelReleaseMode: 'immediate',
      });
    });
    expect(useConfigStore.getState().config.localModelReleaseMode).toBe('immediate');
    await waitFor(
      () => {
        expect(getModelMemorySnapshot).toHaveBeenCalledTimes(2);
      },
      { timeout: 1500 }
    );
  });

  it('refreshes memory snapshot automatically when async live ASR pre-warming completes', async () => {
    render(<LocalModelMemoryModal isOpen={true} onClose={vi.fn()} />);
    await waitFor(() => {
      expect(getModelMemorySnapshot).toHaveBeenCalledTimes(1);
    });

    for (const listener of preparedListeners) {
      listener();
    }

    await waitFor(() => {
      expect(getModelMemorySnapshot).toHaveBeenCalledTimes(2);
    });
  });

  it('skips post-save snapshot refresh when persistConfigImmediately rejects and exposes a11y labels', async () => {
    vi.mocked(persistConfigImmediately).mockRejectedValueOnce(new Error('disk write failed'));

    render(<LocalModelMemoryModal isOpen={true} onClose={vi.fn()} />);
    await waitFor(() => expect(getModelMemorySnapshot).toHaveBeenCalledTimes(1));

    expect(screen.getByRole('button', { name: 'VRAM Release Mode' })).toBeTruthy();

    const liveResidentSwitch = screen.getByRole('switch', {
      name: 'Keep Live Recording Model Resident',
    });
    fireEvent.click(liveResidentSwitch);

    await waitFor(() => {
      expect(persistConfigImmediately).toHaveBeenCalledWith({ keepLiveAsrResident: false });
    });
    await Promise.resolve();
    expect(getModelMemorySnapshot).toHaveBeenCalledTimes(1);

    const gameSwitch = screen.getByRole('switch', { name: 'Game Mode (Auto Release)' });
    fireEvent.click(gameSwitch);
    await waitFor(() => {
      expect(screen.getByRole('textbox', { name: 'Game Process Names' })).toBeTruthy();
    });
  });

  it('formats summary text consistently for release mode, live residency, and game mode', () => {
    const t = (_key: string, options?: Record<string, unknown>) =>
      String(options?.defaultValue ?? _key);
    expect(formatLocalModelPoolSummary(t, 'standard', false, true)).toBe(
      'Standard (5-min Idle TTL)'
    );
    expect(formatLocalModelPoolSummary(t, 'standard', false, false)).toBe(
      'Standard (5-min Idle TTL) · Live ASR On-Demand'
    );
    expect(formatLocalModelPoolSummary(t, 'immediate', true, false)).toBe(
      'Immediate (Release when task ends) · Live ASR On-Demand · Game Mode On'
    );
    expect(formatLocalModelPoolSummary(t, 'immediate', true)).toBe(
      'Immediate (Release when task ends) · Game Mode On'
    );
    expect(formatLocalModelPoolSummary(t, 'never', false)).toBe('Never (Keep in memory)');
  });
});
