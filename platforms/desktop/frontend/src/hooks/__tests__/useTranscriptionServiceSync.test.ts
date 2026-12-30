import { renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  flushConfigPersistence,
  hasPendingConfigPersistence,
} from '../../services/configPersistenceService';
import {
  captionTranscriptionService,
  transcriptionService,
} from '../../services/transcriptionService';
import { useConfigStore } from '../../stores/configStore';
import { useProjectStore } from '../../stores/projectStore';
import { useTranscriptRuntimeStore } from '../../stores/transcriptRuntimeStore';
import { buildTestConfig } from '../../test-utils/configTestUtils';
import { useTranscriptionServiceSync } from '../useTranscriptionServiceSync';

vi.mock('../../services/configPersistenceService', () => ({
  hasPendingConfigPersistence: vi.fn(() => false),
  flushConfigPersistence: vi.fn().mockResolvedValue(undefined),
}));

vi.mock('../../services/transcriptionService', () => ({
  transcriptionService: {
    setModelPath: vi.fn(),
    setLanguage: vi.fn(),
    setEnableITN: vi.fn(),
    setProjectId: vi.fn(),
    prepare: vi.fn().mockResolvedValue(undefined),
  },
  captionTranscriptionService: {
    setModelPath: vi.fn(),
    setLanguage: vi.fn(),
    setEnableITN: vi.fn(),
    prepare: vi.fn().mockResolvedValue(undefined),
  },
}));

describe('useTranscriptionServiceSync', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(hasPendingConfigPersistence).mockReturnValue(false);
    vi.mocked(flushConfigPersistence).mockResolvedValue(undefined);
    vi.mocked(transcriptionService.prepare).mockResolvedValue(undefined);
    vi.mocked(captionTranscriptionService.prepare).mockResolvedValue(undefined);
    useProjectStore.setState({ activeProjectId: null });
    useTranscriptRuntimeStore.setState({ isRecording: false });
    useConfigStore.setState({
      config: buildTestConfig({
        streamingModelPath: 'models/sensevoice',
        keepLiveAsrResident: true,
        asr: {
          selections: {
            live: {
              engine: 'local',
              mode: 'streaming',
              modelId: 'sensevoice',
              modelPath: 'models/sensevoice',
            },
            caption: {
              engine: 'local',
              mode: 'streaming',
              modelId: 'sensevoice',
              modelPath: 'models/sensevoice',
            },
          },
        },
      }),
    });
  });

  it('pre-warms live and caption models when keepLiveAsrResident is enabled and ignores unrelated config edits', async () => {
    renderHook(() => useTranscriptionServiceSync());

    await waitFor(() => {
      expect(transcriptionService.prepare).toHaveBeenCalledTimes(1);
      expect(captionTranscriptionService.prepare).toHaveBeenCalledTimes(1);
    });

    // Unrelated config mutation (e.g. gameModeProcessList) must not re-trigger prepare().
    useConfigStore.setState((state) => ({
      config: {
        ...state.config,
        gameModeProcessList: 'cs2.exe',
      },
    }));
    await Promise.resolve();
    expect(transcriptionService.prepare).toHaveBeenCalledTimes(1);
    expect(captionTranscriptionService.prepare).toHaveBeenCalledTimes(1);
  });

  it('skips background pre-warming when keepLiveAsrResident is disabled and awaits pending config flush on re-enable', async () => {
    const order: string[] = [];
    vi.mocked(hasPendingConfigPersistence).mockReturnValue(true);
    vi.mocked(flushConfigPersistence).mockImplementation(async () => {
      order.push('flush');
    });
    vi.mocked(transcriptionService.prepare).mockImplementation(async () => {
      order.push('prepare-live');
    });

    useConfigStore.setState((state) => ({
      config: {
        ...state.config,
        keepLiveAsrResident: false,
      },
    }));

    renderHook(() => useTranscriptionServiceSync());

    await waitFor(() => {
      expect(transcriptionService.setModelPath).toHaveBeenCalledWith('models/sensevoice');
      expect(captionTranscriptionService.setModelPath).toHaveBeenCalledWith('models/sensevoice');
    });
    expect(transcriptionService.prepare).not.toHaveBeenCalled();
    expect(captionTranscriptionService.prepare).not.toHaveBeenCalled();

    // Turning residency back ON flushes device config BEFORE calling prepare().
    useConfigStore.setState((state) => ({
      config: {
        ...state.config,
        keepLiveAsrResident: true,
      },
    }));

    await waitFor(() => {
      expect(transcriptionService.prepare).toHaveBeenCalledTimes(1);
      expect(captionTranscriptionService.prepare).toHaveBeenCalledTimes(1);
    });
    expect(order).toEqual(['flush', 'prepare-live']);
  });

  it('aborts caption prepare if keepLiveAsrResident turns false while live prepare is in flight', async () => {
    let resolveLivePrepare!: () => void;
    vi.mocked(transcriptionService.prepare).mockImplementation(
      () =>
        new Promise<void>((resolve) => {
          resolveLivePrepare = resolve;
        })
    );

    renderHook(() => useTranscriptionServiceSync());

    await waitFor(() => {
      expect(transcriptionService.prepare).toHaveBeenCalledTimes(1);
    });

    // User toggles residency OFF while live prepare is still running.
    useConfigStore.setState((state) => ({
      config: {
        ...state.config,
        keepLiveAsrResident: false,
      },
    }));
    resolveLivePrepare();
    await Promise.resolve();
    await Promise.resolve();

    expect(captionTranscriptionService.prepare).not.toHaveBeenCalled();
  });

  it('skips prepare when flushing pending config persistence rejects', async () => {
    vi.mocked(hasPendingConfigPersistence).mockReturnValue(true);
    vi.mocked(flushConfigPersistence).mockRejectedValueOnce(new Error('persist failed'));

    renderHook(() => useTranscriptionServiceSync());

    await waitFor(() => {
      expect(flushConfigPersistence).toHaveBeenCalledTimes(1);
    });
    await Promise.resolve();
    expect(transcriptionService.prepare).not.toHaveBeenCalled();
    expect(captionTranscriptionService.prepare).not.toHaveBeenCalled();
  });
});
