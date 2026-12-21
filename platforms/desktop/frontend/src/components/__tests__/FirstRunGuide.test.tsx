import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  listMicrophoneDeviceOptions,
  requestMicrophonePermission,
} from '../../services/audioDeviceService';
import {
  downloadRecommendedOnboardingModels,
  getRecommendedOnboardingConfig,
  getRecommendedOnboardingModels,
} from '../../services/onboardingService';
import { useConfigStore } from '../../stores/configStore';
import { useModelDownloadStore } from '../../stores/modelDownloadStore';
import { useOnboardingStore } from '../../stores/onboardingStore';
import { useTranscriptStore } from '../../test-utils/transcriptStoreTestUtils';
import { FirstRunGuide } from '../FirstRunGuide';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string) => key,
  }),
  initReactI18next: {
    type: '3rdParty',
    init: () => undefined,
  },
}));

vi.mock('../Dropdown', () => ({
  Dropdown: ({
    id,
    value,
    onChange,
    options,
  }: {
    id: string;
    value: string;
    onChange: (value: string) => void;
    options: Array<{ label: string; value: string }>;
  }) => (
    <select aria-label={id} value={value} onChange={(event) => onChange(event.target.value)}>
      {options.map((option) => (
        <option key={option.value} value={option.value}>
          {option.label}
        </option>
      ))}
    </select>
  ),
}));

vi.mock('../../hooks/useFocusTrap', () => ({
  useFocusTrap: vi.fn(),
}));

vi.mock('../../services/onboardingService', () => ({
  getRecommendedOnboardingModels: vi.fn(),
  downloadRecommendedOnboardingModels: vi.fn(),
  getRecommendedOnboardingConfig: vi.fn(),
}));

vi.mock('../../services/modelService', () => ({
  modelService: {
    isModelInstalled: vi.fn().mockResolvedValue(false),
    getModelPath: vi.fn().mockResolvedValue('/models/mock'),
  },
}));

vi.mock('../../services/modelDownloadCoordinator', () => ({
  modelDownloadCoordinator: {
    syncActiveDownloads: vi.fn().mockResolvedValue(undefined),
    cancelDownload: vi.fn().mockResolvedValue(true),
    tryApplyRecommendedOnboardingConfigIfReady: vi.fn().mockResolvedValue(false),
    isDownloading: vi.fn().mockReturnValue(false),
  },
}));

vi.mock('../../services/audioDeviceService', () => ({
  requestMicrophonePermission: vi.fn(),
  listMicrophoneDeviceOptions: vi.fn(),
}));

vi.mock('../../services/storageService', () => ({
  settingsStore: {
    set: vi.fn(),
    get: vi.fn(),
  },
  STORE_KEY_ONBOARDING: 'sona_onboarding',
}));

describe('FirstRunGuide', () => {
  beforeEach(() => {
    localStorage.clear();
    vi.clearAllMocks();
    useModelDownloadStore.setState({ downloads: {}, catalogRevision: 0 });
    vi.mocked(getRecommendedOnboardingModels).mockReturnValue([
      {
        id: 'sensevoice',
        name: 'SenseVoice',
        description: 'settings.descriptions.sensevoice',
        size: '~155 MB',
        language: 'zh,en',
      },
      {
        id: 'silero-v5-vad',
        name: 'Silero V5 VAD',
        description: 'settings.descriptions.silero_v5_vad',
        size: '629KB',
        language: 'zh,en',
      },
    ] as any);
    vi.mocked(downloadRecommendedOnboardingModels).mockResolvedValue({
      streamingModelPath: '/models/live',
      batchModelPath: '/models/batch',
      vadModelPath: '/models/vad',
    });
    vi.mocked(getRecommendedOnboardingConfig).mockReturnValue({
      streamingModelPath: '/models/live',
      batchModelPath: '/models/batch',
      liveVadModelPath: '/models/vad',
    });
    vi.mocked(requestMicrophonePermission).mockResolvedValue(true);
    vi.mocked(listMicrophoneDeviceOptions).mockResolvedValue([
      { label: 'settings.mic_auto', value: 'default' },
      { label: 'Desk Mic', value: 'desk-mic' },
    ]);

    useTranscriptStore.setState({
      mode: 'create',
      ingestionFocus: 'batch',
    });
    useConfigStore.setState({
      config: {
        ...useConfigStore.getState().config,
        streamingModelPath: '',
        batchModelPath: '',
        microphoneId: 'default',
      },
    });
    useOnboardingStore.setState({
      persistedState: { version: 1, status: 'pending' },
      currentStep: 'models',
      entryContext: 'startup',
      isOpen: true,
      focusStartRecordingToken: 0,
    });
  });

  it('shows only later and download on the models step (no back)', async () => {
    render(<FirstRunGuide />);

    await waitFor(() => {
      screen.getByText('first_run.models.heading');
    });

    screen.getByRole('button', { name: 'first_run.actions.later' });
    screen.getByRole('button', { name: 'first_run.actions.download_recommended' });
    expect(screen.queryByRole('button', { name: 'first_run.actions.back' })).toBeNull();
  });

  it('walks through model download and microphone finish', async () => {
    render(<FirstRunGuide />);

    await waitFor(() => {
      screen.getByText('first_run.models.heading');
    });

    fireEvent.click(screen.getByRole('button', { name: 'first_run.actions.download_recommended' }));

    await waitFor(() => {
      screen.getByRole('button', { name: 'first_run.actions.continue' });
      expect(
        (screen.getByRole('button', { name: 'first_run.actions.continue' }) as HTMLButtonElement)
          .disabled
      ).toBe(false);
    });

    fireEvent.click(screen.getByRole('button', { name: 'first_run.actions.continue' }));

    await waitFor(() => {
      screen.getByText('first_run.microphone.heading');
    });

    await waitFor(() => {
      expect(
        (screen.getByRole('button', { name: 'first_run.actions.finish' }) as HTMLButtonElement)
          .disabled
      ).toBe(false);
    });

    fireEvent.click(screen.getByRole('button', { name: 'first_run.actions.finish' }));

    expect(useConfigStore.getState().config.microphoneId).toBe('default');
    expect(useConfigStore.getState().config.streamingModelPath).toBe('/models/live');
    expect(useConfigStore.getState().config.batchModelPath).toBe('/models/batch');
    expect(useTranscriptStore.getState().mode).toBe('create');
    expect(useTranscriptStore.getState().ingestionFocus).toBe('live');
    expect(useOnboardingStore.getState().persistedState.status).toBe('completed');
    expect(useOnboardingStore.getState().isOpen).toBe(false);
  });

  it('allows later and continue during model download', async () => {
    vi.mocked(downloadRecommendedOnboardingModels).mockImplementation(() => new Promise(() => {}));

    render(<FirstRunGuide />);

    await waitFor(() => {
      screen.getByText('first_run.models.heading');
    });

    screen.getByRole('button', { name: 'first_run.actions.download_recommended' });

    fireEvent.click(screen.getByRole('button', { name: 'first_run.actions.download_recommended' }));

    await waitFor(() => {
      screen.getByRole('button', { name: 'first_run.actions.continue' });
    });

    // Later is NOT disabled during download (download continues in background)
    expect(
      (screen.getByRole('button', { name: 'first_run.actions.later' }) as HTMLButtonElement)
        .disabled
    ).toBe(false);

    // Continue is available to proceed to mic step while downloading
    expect(
      (screen.getByRole('button', { name: 'first_run.actions.continue' }) as HTMLButtonElement)
        .disabled
    ).toBe(false);
  });

  it('can navigate back to models from microphone', async () => {
    useOnboardingStore.setState({ currentStep: 'microphone' });

    render(<FirstRunGuide />);

    await waitFor(() => {
      screen.getByText('first_run.microphone.heading');
      expect(
        (screen.getByRole('button', { name: 'first_run.actions.back' }) as HTMLButtonElement)
          .disabled
      ).toBe(false);
    });

    fireEvent.click(screen.getByRole('button', { name: 'first_run.actions.back' }));

    await waitFor(() => {
      screen.getByText('first_run.models.heading');
    });
  });

  it('allows deferring from the models step', async () => {
    render(<FirstRunGuide />);

    await waitFor(() => {
      expect(
        (screen.getByRole('button', { name: 'first_run.actions.later' }) as HTMLButtonElement)
          .disabled
      ).toBe(false);
    });

    fireEvent.click(screen.getByRole('button', { name: 'first_run.actions.later' }));

    await waitFor(() => {
      expect(useOnboardingStore.getState().persistedState.status).toBe('deferred');
      expect(useOnboardingStore.getState().isOpen).toBe(false);
    });
  });

  it('preserves live download progress and allows cancelling when reopened from notification', async () => {
    const { modelDownloadCoordinator } = await import('../../services/modelDownloadCoordinator');
    useModelDownloadStore.getState().startDownload({
      modelId: 'sensevoice',
      modelName: 'SenseVoice',
      downloadId: 'dl-sensevoice-1',
    });
    useModelDownloadStore.getState().updateProgress('dl-sensevoice-1', {
      progress: 64,
      statusText: 'Downloading 64%',
    });

    const { rerender } = render(<FirstRunGuide />);

    // Defer (close) and reopen FirstRunGuide
    fireEvent.click(screen.getByRole('button', { name: 'first_run.actions.later' }));
    await waitFor(() => {
      expect(useOnboardingStore.getState().isOpen).toBe(false);
    });

    useOnboardingStore.getState().reopen('models', 'startup');
    rerender(<FirstRunGuide />);

    await waitFor(() => {
      screen.getByText('Downloading 64%');
      screen.getByText('64%');
      screen.getByRole('button', { name: 'first_run.actions.continue' });
    });

    const cancelBtn = screen.getByRole('button', { name: 'common.cancel SenseVoice' });
    fireEvent.click(cancelBtn);
    expect(modelDownloadCoordinator.cancelDownload).toHaveBeenCalledWith('sensevoice');
  });
});
