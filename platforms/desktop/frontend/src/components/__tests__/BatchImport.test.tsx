import { open } from '@tauri-apps/plugin-dialog';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { historyService } from '../../services/historyService';
import { transcriptionService } from '../../services/transcriptionService';
import { useBatchQueueStore } from '../../stores/batchQueueStore';
import { useConfigStore } from '../../stores/configStore';
import { useDialogStore } from '../../stores/dialogStore';
import { useOnboardingStore } from '../../stores/onboardingStore';
import { useTranscriptStore } from '../../test-utils/transcriptStoreTestUtils';
import { requestBatchImportPicker } from '../../utils/batchImportTrigger';
import { BatchImport } from '../BatchImport';

// Mock dependencies
vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: vi.fn((path) => `asset://${path}`),
}));

vi.mock('../../services/tauri/invoke', () => ({
  invokeTauri: vi.fn((cmd, args: any) => {
    if (cmd === 'check_media_formats') {
      return Promise.resolve(args?.paths?.map(() => true) || []);
    }
    return Promise.resolve();
  }),
}));

vi.mock('@tauri-apps/api/path', () => ({
  tempDir: vi.fn(() => Promise.resolve('/tmp')),
  join: vi.fn((...args) => Promise.resolve(args.join('/'))),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));

vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({
    listen: vi.fn().mockResolvedValue(() => {}),
  }),
}));

vi.mock('@tauri-apps/plugin-dialog', () => ({
  open: vi.fn(),
  message: vi.fn(),
}));

vi.mock('@tauri-apps/plugin-fs', () => ({
  exists: vi.fn(() => Promise.resolve(false)),
  remove: vi.fn(() => Promise.resolve()),
  mkdir: vi.fn(() => Promise.resolve()),
  writeTextFile: vi.fn(() => Promise.resolve()),
  readTextFile: vi.fn(() => Promise.resolve('')),
  BaseDirectory: { AppData: 1, Resource: 2, AppLocalData: 3 },
}));

// Mock transcription service
vi.mock('../../services/tauri/taskLedger', () => ({
  taskLedgerUpsertTask: vi.fn().mockResolvedValue({ version: 1, updatedAt: null, tasks: [] }),
  taskLedgerPatchTask: vi.fn().mockResolvedValue({ version: 1, updatedAt: null, tasks: [] }),
  taskLedgerRemoveTask: vi.fn().mockResolvedValue({ version: 1, updatedAt: null, tasks: [] }),
  taskLedgerClearResolved: vi.fn().mockResolvedValue({ version: 1, updatedAt: null, tasks: [] }),
  taskLedgerLoadSnapshot: vi.fn().mockResolvedValue({ version: 1, updatedAt: null, tasks: [] }),
}));

vi.mock('../../services/transcriptionService', () => ({
  transcriptionService: {
    setModelPath: vi.fn(),
    setEnableITN: vi.fn(),
    setITNModelPaths: vi.fn(),

    transcribeFile: vi.fn(),
  },
}));

vi.mock('../../services/modelService', () => ({
  PRESET_MODELS: [],
  PRESET_MODELS_MAP: new Map(),
  modelService: {
    getEnabledITNModelPaths: vi.fn().mockResolvedValue(['/itn/path']),
  },
}));

vi.mock('../../services/historyService', async () => {
  const { createHistoryServiceMockModule } = await import('../../__tests__/testUtils/history');
  return createHistoryServiceMockModule();
});

vi.mock('../../stores/projectStore', () => ({
  useProjectStore: Object.assign(
    (selector: (state: any) => unknown) =>
      selector({
        activeProjectId: null,
        getActiveProject: vi.fn(() => null),
        getProjectById: vi.fn(() => null),
        setActiveProjectId: vi.fn().mockResolvedValue(undefined),
      }),
    {
      getState: () => ({
        activeProjectId: null,
        getActiveProject: vi.fn(() => null),
        getProjectById: vi.fn(() => null),
        setActiveProjectId: vi.fn().mockResolvedValue(undefined),
      }),
    }
  ),
}));

vi.mock('react-i18next', async () => {
  const { createReactI18nextMock } = await import('../../__tests__/testUtils/i18n');
  return createReactI18nextMock();
});

describe('BatchImport Integration', () => {
  beforeEach(() => {
    vi.useRealTimers();
    localStorage.clear();
    // Reset stores
    useTranscriptStore.setState({
      segments: [],
      audioUrl: null,
    });

    useConfigStore.setState({
      config: {
        ...useConfigStore.getState().config,
        streamingModelPath: '/path/to/model',
        batchModelPath: '/mock/batch/model',
        livePunctuationModelPath: '',
        enableITN: false,
        theme: 'auto',
        font: 'system',
        language: 'en',
        appLanguage: 'auto',
      },
    });

    useBatchQueueStore.setState({
      queueItems: [],
      activeItemId: null,
      isQueueProcessing: false,
    });
    useOnboardingStore.setState({
      persistedState: { version: 1, status: 'pending' },
      currentStep: 'microphone',
      entryContext: 'startup',
      isOpen: false,
      focusStartRecordingToken: 0,
    });

    vi.clearAllMocks();
  });

  it('renders drop zone initially', () => {
    render(<BatchImport />);
    screen.getByText('batch.drop_title');
    screen.getByText('batch.drop_desc');
    expect(screen.queryByRole('button', { name: 'automation.open_settings' })).toBeNull();
  });

  it('renders primary select file button and secondary stream button in drop zone', async () => {
    vi.mocked(open).mockResolvedValue(['/path/to/test.wav']);
    render(<BatchImport />);

    const selectFileBtn = screen.getByRole('button', { name: 'batch.select_file' });
    expect(selectFileBtn.classList.contains('btn-primary')).toBe(true);

    const streamBtn = screen.getByRole('button', { name: 'batch.import_stream' });
    expect(streamBtn.classList.contains('btn-secondary')).toBe(true);

    fireEvent.click(selectFileBtn);
    await waitFor(() => {
      expect(open).toHaveBeenCalled();
    });
  });

  it('adds files to queue and starts processing automatically', async () => {
    let finishTranscription!: () => void;
    const transcriptionGate = new Promise<void>((resolve) => {
      finishTranscription = resolve;
    });
    const transcriptSegments = [{ id: '1', start: 0, end: 1, text: 'Test', isFinal: true }];

    // Keep transcription pending until the processing-state assertions complete.
    const mockTranscribe = vi
      .mocked(transcriptionService.transcribeFile)
      .mockImplementation(async (_path, onProgress, onSegment) => {
        if (onProgress) onProgress(10);
        if (onSegment) onSegment(transcriptSegments[0]);
        await transcriptionGate;
        return transcriptSegments;
      });

    render(<BatchImport />);

    const { addFiles } = useBatchQueueStore.getState();

    await act(async () => {
      addFiles(['/path/to/test.wav']);
    });

    // 1. Check if sidebar appears
    await waitFor(() => {
      screen.getByText('Queue (1)');
    });

    // 2. Check if processing view appears
    await waitFor(() => {
      expect(screen.getAllByText('batch.group_processing').length).toBeGreaterThan(0);
    });

    // 3. Check progress bar updates
    const progressBars = screen.getAllByRole('progressbar');
    expect(progressBars.length).toBeGreaterThan(0);
    expect(progressBars[0].getAttribute('aria-valuenow')).toBe('10');

    // 4. Check if service was called
    expect(mockTranscribe).toHaveBeenCalled();

    await act(async () => {
      finishTranscription();
      await transcriptionGate;
    });

    // 5. Verify the full history persistence contract succeeds
    await waitFor(() => {
      expect(screen.getAllByText('batch.file_complete').length).toBeGreaterThan(0);
    });

    expect(historyService.saveImportedFile).toHaveBeenCalledWith(
      '/path/to/test.wav',
      [{ id: '1', start: 0, end: 1, text: 'Test', isFinal: true }],
      1,
      undefined,
      null,
      expect.any(String),
      { mode: 'managed', token: 'audio-job' }
    );
    expect(historyService.saveImportedFile).toHaveBeenCalledTimes(1);
    expect(historyService.updateTranscript).not.toHaveBeenCalled();
    expect(useBatchQueueStore.getState().queueItems[0]).toMatchObject({
      historyId: 'mock-history-id',
      segments: transcriptSegments,
    });
  });

  it('shows error state when transcription fails', async () => {
    vi.mocked(transcriptionService.transcribeFile).mockRejectedValue(new Error('Mock Error'));

    render(<BatchImport />);

    const { addFiles } = useBatchQueueStore.getState();

    await act(async () => {
      addFiles(['/path/to/fail.wav']);
    });

    await waitFor(() => {
      expect(screen.getAllByText('batch.group_failed').length).toBeGreaterThan(0);
    });

    // Error details
    const sidebar = screen.getByRole('list', { name: /Queue/ });
    expect(within(sidebar).getByText('batch.group_failed')).toBeDefined();
  });

  it('can remove items from queue', async () => {
    render(<BatchImport />);
    const { addFiles } = useBatchQueueStore.getState();

    await act(async () => {
      addFiles(['/path/to/file1.wav', '/path/to/file2.wav']);
    });

    // Wait for list
    const sidebar = await screen.findByRole('list', { name: /Queue/ });

    // Check initial length
    await waitFor(() => {
      expect(within(sidebar).getAllByRole('listitem')).toHaveLength(2);
    });

    // Find remove button for first item
    const removeBtns = within(sidebar).getAllByLabelText('common.delete_item');
    fireEvent.click(removeBtns[0]);

    await waitFor(() => {
      expect(within(sidebar).getAllByRole('listitem')).toHaveLength(1);
    });
  });

  it('allows clearing the queue', async () => {
    render(<BatchImport />);
    const { addFiles } = useBatchQueueStore.getState();

    await act(async () => {
      addFiles(['/path/to/file1.wav']);
    });

    await waitFor(() => {
      screen.getByText('Queue (1)');
    });

    const clearTrigger = screen.getByTestId('queue-clear-trigger');
    fireEvent.click(clearTrigger);
    const clearAllBtn = screen.getByRole('menuitem', { name: /batch\.clear_all/ });
    fireEvent.click(clearAllBtn);

    await waitFor(() => {
      expect(screen.queryByText('Queue (1)')).toBeNull();
      // Should revert to drop zone
      screen.getByText('batch.drop_title');
    });
  });

  it('allows adding more files while queue is processing', async () => {
    // Setup initial state with processing item
    useBatchQueueStore.setState({
      queueItems: [
        {
          id: '1',
          filename: 'processing.wav',
          filePath: '/path/to/processing.wav',
          status: 'processing',
          progress: 50,
          segments: [],
          audioUrl: 'asset:///path/to/processing.wav',
          projectId: null,
        },
      ],
      activeItemId: '1',
      isQueueProcessing: true,
    });

    render(<BatchImport />);

    // Check if processing view is shown
    screen.getByText('batch.group_processing');
    expect(screen.queryByRole('button', { name: 'automation.open_settings' })).toBeNull();

    // Check if "Add more files" button is present and NOT disabled
    const addButton = screen.getByRole('button', {
      name: 'batch.add_more',
    }) as HTMLButtonElement;
    expect(addButton).toBeDefined();
    expect(addButton.disabled).toBe(false);

    // Verify clicking it triggers file dialog
    fireEvent.click(addButton);
  });

  it('reopens onboarding when selecting a file without an Batch Model', async () => {
    useConfigStore.setState({
      config: {
        ...useConfigStore.getState().config,
        batchModelPath: '',
      },
    });
    vi.mocked(open).mockResolvedValue(['/path/to/test.wav']);

    render(<BatchImport />);

    const selectButton = screen.getByRole('button', { name: 'batch.select_file' });
    await act(async () => {
      fireEvent.click(selectButton);
    });

    expect(useOnboardingStore.getState().isOpen).toBe(true);
    expect(useOnboardingStore.getState().currentStep).toBe('models');
  });

  it('opens the file picker when requested via batch import trigger event', async () => {
    vi.mocked(open).mockResolvedValue(['/path/to/test.wav']);
    render(<BatchImport />);

    await act(async () => {
      requestBatchImportPicker();
    });

    await waitFor(() => {
      expect(open).toHaveBeenCalledTimes(1);
    });
  });

  it('ignores overlapping picker triggers while a file dialog is already open', async () => {
    let resolvePicker!: (value: string[] | null) => void;
    vi.mocked(open).mockImplementation(
      () =>
        new Promise((resolve) => {
          resolvePicker = resolve;
        })
    );
    render(<BatchImport />);

    await act(async () => {
      requestBatchImportPicker();
      requestBatchImportPicker();
    });

    expect(open).toHaveBeenCalledTimes(1);

    await act(async () => {
      resolvePicker(null);
    });

    await act(async () => {
      requestBatchImportPicker();
    });
    expect(open).toHaveBeenCalledTimes(2);
  });

  it('resets the picker in-flight lock after an error so subsequent triggers work', async () => {
    const showErrorSpy = vi.spyOn(useDialogStore.getState(), 'showError').mockResolvedValue();
    vi.mocked(open)
      .mockRejectedValueOnce(new Error('Dialog failed'))
      .mockResolvedValueOnce(['/path/to/retry.wav']);
    render(<BatchImport />);

    await act(async () => {
      requestBatchImportPicker();
    });
    await waitFor(() => {
      expect(open).toHaveBeenCalledTimes(1);
      expect(showErrorSpy).toHaveBeenCalledTimes(1);
    });

    await act(async () => {
      requestBatchImportPicker();
    });
    await waitFor(() => {
      expect(open).toHaveBeenCalledTimes(2);
    });
    showErrorSpy.mockRestore();
  });
});
