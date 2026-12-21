import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useConfigStore } from '../../stores/configStore';
import { useModelDownloadStore } from '../../stores/modelDownloadStore';
import { RECOMMENDED_RECOGNITION_MODEL_ID, RECOMMENDED_VAD_MODEL_ID } from '../../utils/onboarding';
import { modelDownloadCoordinator } from '../modelDownloadCoordinator';
import { modelService } from '../modelService';
import { checkDownloadOnMeteredNetwork } from '../networkDownloadGuard';
import { downloadRecommendedOnboardingModels } from '../onboardingService';

vi.mock('../modelService', () => ({
  modelService: {
    downloadModel: vi.fn(),
    isModelInstalled: vi.fn(),
    getModelPath: vi.fn(),
  },
}));

vi.mock('../networkDownloadGuard', () => ({
  checkDownloadOnMeteredNetwork: vi.fn().mockResolvedValue({ allowed: true, reason: 'allowed' }),
  MeteredDownloadCancelledError: class MeteredDownloadCancelledError extends Error {
    constructor() {
      super('Metered download cancelled');
      this.name = 'MeteredDownloadCancelledError';
    }
  },
}));

vi.mock('../tauri/app', () => ({
  cancelDownload: vi.fn().mockResolvedValue(true),
  listActiveDownloads: vi.fn().mockResolvedValue([]),
}));

describe('modelDownloadCoordinator & onboardingService unification', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    modelDownloadCoordinator.resetForTests();
    useModelDownloadStore.setState({ downloads: {}, catalogRevision: 0 });
    useConfigStore.setState({
      config: {
        ...useConfigStore.getState().config,
        streamingModelPath: '',
        batchModelPath: '',
        liveVadModelPath: '',
        batchVadModelPath: '',
      },
    });
    vi.mocked(modelService.isModelInstalled).mockResolvedValue(false);
    vi.mocked(modelService.getModelPath).mockImplementation(async (id) => `/models/${id}`);
    vi.mocked(checkDownloadOnMeteredNetwork).mockResolvedValue({
      allowed: true,
      reason: 'allowed',
    });
  });

  afterEach(() => {
    modelDownloadCoordinator.resetForTests();
  });

  it('deduplicates concurrent downloads for the same modelId across callers', async () => {
    const { promise, resolve } = Promise.withResolvers<string>();
    vi.mocked(modelService.downloadModel).mockImplementation(async () => promise);

    const onSuccess1 = vi.fn();
    const onSuccess2 = vi.fn();

    const p1 = modelDownloadCoordinator.downloadModel({
      modelId: RECOMMENDED_RECOGNITION_MODEL_ID,
      modelName: 'SenseVoice',
      onSuccess: onSuccess1,
    });
    const p2 = modelDownloadCoordinator.downloadModel({
      modelId: RECOMMENDED_RECOGNITION_MODEL_ID,
      modelName: 'SenseVoice',
      onSuccess: onSuccess2,
    });

    expect(modelService.downloadModel).toHaveBeenCalledTimes(1);
    expect(
      useModelDownloadStore.getState().downloads[RECOMMENDED_RECOGNITION_MODEL_ID]?.status
    ).toBe('downloading');

    resolve('/models/sensevoice');
    const [r1, r2] = await Promise.all([p1, p2]);

    expect(r1).toBe('/models/sensevoice');
    expect(r2).toBe('/models/sensevoice');
    expect(onSuccess1).toHaveBeenCalledWith('/models/sensevoice');
    expect(onSuccess2).toHaveBeenCalledWith('/models/sensevoice');
    expect(
      useModelDownloadStore.getState().downloads[RECOMMENDED_RECOGNITION_MODEL_ID]?.status
    ).toBe('completed');
  });

  it('cancels an active download initiated from another entry point', async () => {
    let signalRef: AbortSignal | undefined;
    vi.mocked(modelService.downloadModel).mockImplementation(async (_id, _cb, signal) => {
      signalRef = signal;
      return new Promise((_, reject) => {
        signal?.addEventListener('abort', () => reject(new Error('Download cancelled')));
      });
    });

    const downloadPromise = modelDownloadCoordinator.downloadModel({
      modelId: RECOMMENDED_RECOGNITION_MODEL_ID,
      modelName: 'SenseVoice',
    });

    expect(modelDownloadCoordinator.isDownloading(RECOMMENDED_RECOGNITION_MODEL_ID)).toBe(true);

    await modelDownloadCoordinator.cancelDownload(RECOMMENDED_RECOGNITION_MODEL_ID);
    await expect(downloadPromise).rejects.toThrow('Download cancelled');

    expect(signalRef?.aborted).toBe(true);
    expect(
      useModelDownloadStore.getState().downloads[RECOMMENDED_RECOGNITION_MODEL_ID]?.status
    ).toBe('cancelled');
    expect(modelDownloadCoordinator.isDownloading(RECOMMENDED_RECOGNITION_MODEL_ID)).toBe(false);
  });

  it('automatically applies recommended onboarding config once both models are installed', async () => {
    const installed = new Set<string>([RECOMMENDED_VAD_MODEL_ID]);
    vi.mocked(modelService.isModelInstalled).mockImplementation(async (id) => installed.has(id));
    vi.mocked(modelService.downloadModel).mockImplementation(async (id) => {
      installed.add(id);
      return `/models/${id}`;
    });

    await modelDownloadCoordinator.downloadModel({
      modelId: RECOMMENDED_RECOGNITION_MODEL_ID,
      modelName: 'SenseVoice',
    });

    const config = useConfigStore.getState().config;
    expect(config.streamingModelPath).toBe(`/models/${RECOMMENDED_RECOGNITION_MODEL_ID}`);
    expect(config.batchModelPath).toBe(`/models/${RECOMMENDED_RECOGNITION_MODEL_ID}`);
    expect(config.liveVadModelPath).toBe(`/models/${RECOMMENDED_VAD_MODEL_ID}`);
    expect(config.batchVadModelPath).toBe(`/models/${RECOMMENDED_VAD_MODEL_ID}`);
    expect(config.enableITN).toBe(true);
  });

  it('does not overwrite existing recognition model config when recommended models finish', async () => {
    useConfigStore.setState({
      config: {
        ...useConfigStore.getState().config,
        streamingModelPath: '/models/custom-streaming',
        batchModelPath: '/models/custom-batch',
      },
    });
    vi.mocked(modelService.isModelInstalled).mockResolvedValue(true);
    vi.mocked(modelService.downloadModel).mockResolvedValue(
      `/models/${RECOMMENDED_RECOGNITION_MODEL_ID}`
    );

    await modelDownloadCoordinator.downloadModel({
      modelId: RECOMMENDED_RECOGNITION_MODEL_ID,
      modelName: 'SenseVoice',
    });

    const config = useConfigStore.getState().config;
    expect(config.streamingModelPath).toBe('/models/custom-streaming');
    expect(config.batchModelPath).toBe('/models/custom-batch');
  });

  it('skips already-installed models and attaches to in-progress downloads in downloadRecommendedOnboardingModels', async () => {
    const recognitionDeferred = Promise.withResolvers<string>();
    vi.mocked(modelService.isModelInstalled).mockImplementation(
      async (id) => id === RECOMMENDED_VAD_MODEL_ID
    );
    vi.mocked(modelService.downloadModel).mockImplementation(
      async () => recognitionDeferred.promise
    );

    // Simulate Settings already downloading SenseVoice
    const settingsDownload = modelDownloadCoordinator.downloadModel({
      modelId: RECOMMENDED_RECOGNITION_MODEL_ID,
      modelName: 'SenseVoice',
    });

    // Trigger FirstRunGuide download while SenseVoice is downloading and Silero VAD is installed
    const onboardingDownload = downloadRecommendedOnboardingModels();

    // Should NOT prompt metered network check (no new downloads needed) and NOT duplicate downloadModel
    await Promise.resolve();
    await Promise.resolve();
    expect(checkDownloadOnMeteredNetwork).not.toHaveBeenCalled();
    expect(modelService.downloadModel).toHaveBeenCalledTimes(1);

    recognitionDeferred.resolve(`/models/${RECOMMENDED_RECOGNITION_MODEL_ID}`);
    const [settingsPath, onboardingPaths] = await Promise.all([
      settingsDownload,
      onboardingDownload,
    ]);

    expect(settingsPath).toBe(`/models/${RECOMMENDED_RECOGNITION_MODEL_ID}`);
    expect(onboardingPaths).toEqual({
      streamingModelPath: `/models/${RECOMMENDED_RECOGNITION_MODEL_ID}`,
      batchModelPath: `/models/${RECOMMENDED_RECOGNITION_MODEL_ID}`,
      vadModelPath: `/models/${RECOMMENDED_VAD_MODEL_ID}`,
    });
  });
});
