import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  createCompletedHistoryItem,
  createLiveRecordingDraftHandle as createDraftHandle,
  resetLiveRecordHistoryMocks,
} from '../../__tests__/testUtils/liveRecord';
import { addLlmModel, setFeatureModelSelection } from '../../services/llm/state';
import { pipelineExecutionEngine } from '../../services/pipeline/pipelineExecutionEngine';
import { polishService } from '../../services/polishService';
import { translationService } from '../../services/translationService';
import { useConfigStore } from '../../stores/configStore';
import { useHistoryStore } from '../../stores/historyStore';
import { useOnboardingStore } from '../../stores/onboardingStore';
import { useProjectStore } from '../../stores/projectStore';
import { useTranscriptRuntimeStore } from '../../stores/transcriptRuntimeStore';
import { useTranscriptStore as useCanonicalTranscriptStore } from '../../stores/transcriptStore';
import { useTranscriptStore } from '../../test-utils/transcriptStoreTestUtils';
import { DEFAULT_PROJECT_PIPELINE } from '../../types/project';
import { LiveRecord } from '../LiveRecord';

// Mock Tauri invoke
const mockInvoke = vi.fn().mockResolvedValue(undefined);
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args: any) => mockInvoke(cmd, args),
  convertFileSrc: vi.fn((path: string) => `asset://${path}`),
}));

type RecordingEventEnvelope = { payload: Record<string, unknown> };

const recordingEvents = vi.hoisted(
  () => new Map<string, Set<(event: RecordingEventEnvelope) => void>>()
);
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (event: string, callback: (event: RecordingEventEnvelope) => void) => {
    const callbacks = recordingEvents.get(event) ?? new Set();
    callbacks.add(callback);
    recordingEvents.set(event, callbacks);
    return () => {
      callbacks.delete(callback);
      if (callbacks.size === 0) recordingEvents.delete(event);
    };
  }),
}));

function emitRecordingEvent(sessionId: string, payload: Record<string, unknown>) {
  for (const callback of [...(recordingEvents.get(`recording-translation-${sessionId}`) ?? [])]) {
    callback({ payload: { sessionId, ...payload } });
  }
}

function completeRecordingTranslations(sessionId: string) {
  emitRecordingEvent(sessionId, { stage: 'background_complete' });
}

// Hoist mocks to share between singleton and class instances
const transcriptionMocks = vi.hoisted(() => {
  const start = vi.fn().mockResolvedValue(undefined);
  const stop = vi.fn().mockResolvedValue(undefined);
  return {
    mockStart: start,
    mockStartNative: vi.fn((...args: unknown[]) => start(...args)),
    mockStartExternal: vi.fn((...args: unknown[]) => start(...args)),
    mockStop: stop,
    mockStopNativeCapture: vi.fn(async () => {
      await stop();
      return '/mock/path/to/audio.wav';
    }),
    mockSoftStop: vi.fn().mockResolvedValue(undefined),
    mockPauseStream: vi.fn().mockResolvedValue(undefined),
    mockResumeStream: vi.fn().mockResolvedValue(undefined),
    mockPrepare: vi.fn().mockResolvedValue(undefined),
    mockSendAudioInt16: vi.fn(),
    mockSetModelPath: vi.fn(),
    mockSetLanguage: vi.fn(),
    mockSetEnableITN: vi.fn(),
    mockSetITNModelPaths: vi.fn(),
    mockSetProjectId: vi.fn(),
    mockTerminate: vi.fn().mockResolvedValue(undefined),
  };
});
const {
  mockStart,
  mockStartNative,
  mockStartExternal,
  mockStop,
  mockStopNativeCapture,
  mockSoftStop,
  mockPauseStream,
  mockResumeStream,
  mockPrepare,
} = transcriptionMocks;

// Mock transcription service
vi.mock('../../services/transcriptionService', async () => {
  const { createLiveRecordTranscriptionServiceMockModule } = await vi.importActual<
    typeof import('../../__tests__/testUtils/liveRecord')
  >('../../__tests__/testUtils/liveRecord');
  return createLiveRecordTranscriptionServiceMockModule(transcriptionMocks);
});

// Mock model service
vi.mock('../../services/modelService', () => ({
  PRESET_MODELS: [],
  PRESET_MODELS_MAP: new Map(),
  modelService: {
    isITNModelInstalled: vi.fn().mockResolvedValue(false),
    getITNModelPath: vi.fn().mockResolvedValue('/path/to/itn'),
    getEnabledITNModelPaths: vi.fn().mockResolvedValue(['/path/to/itn']),
  },
}));

// Mock history service
const mockLiveRecordHistory = vi.hoisted(() => ({
  mockSaveRecording: vi.fn(),
  mockSaveNativeRecording: vi.fn(),
  mockCreateLiveRecordingDraft: vi.fn(),
  mockCompleteLiveRecordingDraft: vi.fn(),
  mockDeleteRecording: vi.fn(),
}));
const { mockCreateLiveRecordingDraft, mockCompleteLiveRecordingDraft } = mockLiveRecordHistory;

vi.mock('../../services/historyService', async () => {
  const { createLiveRecordHistoryServiceMockModule } = await vi.importActual<
    typeof import('../../__tests__/testUtils/liveRecord')
  >('../../__tests__/testUtils/liveRecord');
  return createLiveRecordHistoryServiceMockModule(mockLiveRecordHistory, {
    saveImportedFileResult: { id: 'test-id' },
  });
});

// Mock caption window service
vi.mock('../../services/captionWindowService', () => ({
  captionWindowService: {
    open: vi.fn().mockResolvedValue(undefined),
    close: vi.fn().mockResolvedValue(undefined),
    isOpen: vi.fn().mockResolvedValue(true),
    sendSegments: vi.fn().mockResolvedValue(undefined),
    setAlwaysOnTop: vi.fn().mockResolvedValue(undefined),
    setClickThrough: vi.fn().mockResolvedValue(undefined),
    updateStyle: vi.fn().mockResolvedValue(undefined),
  },
}));

vi.mock('@tauri-apps/plugin-fs', () => ({
  exists: vi.fn(() => Promise.resolve(false)),
  remove: vi.fn(() => Promise.resolve()),
  mkdir: vi.fn(() => Promise.resolve()),
  writeFile: vi.fn(() => Promise.resolve()),
  writeTextFile: vi.fn(() => Promise.resolve()),
  readTextFile: vi.fn(() => Promise.resolve('')),
  BaseDirectory: { AppData: 1, Resource: 2, AppLocalData: 3 },
}));

// Mock translation
const mockT = (key: string) => key;
vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: mockT,
  }),
  initReactI18next: {
    type: '3rdParty',
    init: () => undefined,
  },
}));

// Mock icons
vi.mock('lucide-react', () => ({
  Pause: () => 'Pause',
  Play: () => 'Play',
  Square: () => 'Square',
  Mic: () => 'Mic',
  Monitor: () => 'Monitor',
  FileAudio: () => 'FileAudio',
}));

describe('LiveRecord', () => {
  let capturedOnSegment: any = null;

  beforeEach(async () => {
    vi.useFakeTimers();
    recordingEvents.clear();
    capturedOnSegment = null;
    localStorage.clear();
    mockInvoke.mockResolvedValue(undefined);
    resetLiveRecordHistoryMocks(mockLiveRecordHistory, {
      saveRecordingResult: { id: 'test-id', title: 'Recording test', projectId: null },
      saveNativeRecordingResult: { id: 'test-id', title: 'Recording test', projectId: null },
    });

    mockStart.mockImplementation((onSeg: any) => {
      capturedOnSegment = onSeg;
      return Promise.resolve();
    });

    const raf = vi.fn((cb) => setTimeout(cb, 16));
    const caf = vi.fn((id) => clearTimeout(id));

    vi.stubGlobal('requestAnimationFrame', raf);
    vi.stubGlobal('cancelAnimationFrame', caf);
    window.requestAnimationFrame = raf as any;
    window.cancelAnimationFrame = caf as any;

    // Mock Media APIs
    vi.stubGlobal(
      'MediaStream',
      class {
        tracks: any[];
        constructor(tracks?: any[]) {
          this.tracks = tracks || [{ stop: vi.fn() }];
        }
        getAudioTracks() {
          return this.tracks;
        }
        getVideoTracks() {
          return [];
        }
        getTracks() {
          return this.tracks;
        }
      }
    );

    vi.stubGlobal(
      'MediaRecorder',
      class {
        state = 'inactive';
        stream: any;
        ondataavailable: ((e: any) => void) | null = null;
        onstop: (() => void) | null = null;
        mimeType = 'audio/webm';

        constructor(stream: any) {
          this.stream = stream;
        }
        start() {
          this.state = 'recording';
        }
        stop() {
          this.state = 'inactive';
          if (this.onstop) this.onstop();
        }
        pause() {
          this.state = 'paused';
        }
        resume() {
          this.state = 'recording';
        }
        static isTypeSupported() {
          return true;
        }
      }
    );

    // Mock AudioContext
    vi.stubGlobal(
      'AudioContext',
      class {
        state = 'running';
        destination = {};
        createMediaStreamSource() {
          return { connect: vi.fn() };
        }
        createAnalyser() {
          return {
            fftSize: 2048,
            frequencyBinCount: 1024,
            getByteFrequencyData: vi.fn(),
            connect: vi.fn(),
          };
        }
        audioWorklet = {
          addModule: vi.fn().mockResolvedValue(undefined),
        };
        close() {
          return Promise.resolve();
        }
        suspend() {
          return Promise.resolve();
        }
        resume() {
          return Promise.resolve();
        }
      }
    );

    vi.stubGlobal(
      'AudioWorkletNode',
      class {
        port = {
          onmessage: null,
        };
        connect = vi.fn();
      }
    );

    // Mock getUserMedia
    if (!navigator.mediaDevices) {
      Object.defineProperty(navigator, 'mediaDevices', {
        value: {},
        writable: true,
      });
    }
    navigator.mediaDevices.getUserMedia = vi.fn().mockResolvedValue(new MediaStream());
    navigator.mediaDevices.getDisplayMedia = vi.fn().mockResolvedValue(new MediaStream());

    // Mock Canvas
    HTMLCanvasElement.prototype.getContext = vi.fn(() => ({
      clearRect: vi.fn(),
      createLinearGradient: vi.fn(() => ({ addColorStop: vi.fn() })),
      fillRect: vi.fn(),
      fillStyle: '',
    })) as any;

    // Setup store config
    const { useConfigStore } = await import('../../stores/configStore');
    act(() => {
      useConfigStore.setState({
        config: {
          ...useConfigStore.getState().config,
          streamingModelPath: '/path/to/model',
          batchModelPath: '/path/to/model',
        },
      });
      useOnboardingStore.setState({
        persistedState: { version: 1, status: 'pending' },
        currentStep: 'microphone',
        entryContext: 'startup',
        isOpen: false,
        focusStartRecordingToken: 0,
      });
    });

    // Reset mocks
    mockStart.mockClear();
    mockStartNative.mockReset();
    mockStartNative.mockImplementation((...args: any[]) => mockStart(...args));
    mockStartExternal.mockReset();
    mockStartExternal.mockImplementation((...args: any[]) => mockStart(...args));
    mockStop.mockClear();
    mockStopNativeCapture.mockReset();
    mockStopNativeCapture.mockImplementation(async (sessionId?: string) => {
      await mockStop();
      if (sessionId) completeRecordingTranslations(sessionId);
      return '/mock/path/to/audio.wav';
    });
    mockSoftStop.mockReset();
    mockSoftStop.mockImplementation(async (sessionId?: string) => {
      if (sessionId) completeRecordingTranslations(sessionId);
    });
    mockPauseStream.mockClear();
    mockResumeStream.mockClear();
    mockPrepare.mockClear();
  });

  afterEach(async () => {
    localStorage.clear();
    // Reset store state
    const { useTranscriptStore } = await import('../../test-utils/transcriptStoreTestUtils');
    act(() => {
      useTranscriptStore.setState({
        isRecording: false,
        isPaused: false,
        isCaptionMode: false,
        segments: [],
        audioUrl: null,
        sourceHistoryId: null,
        title: '',
        icon: null,
      });
      useTranscriptRuntimeStore.setState({ isAgentRecording: false });
      useOnboardingStore.setState({
        persistedState: { version: 1, status: 'pending' },
        currentStep: 'microphone',
        entryContext: 'startup',
        isOpen: false,
        focusStartRecordingToken: 0,
      });
    });
    vi.useRealTimers();
    vi.clearAllMocks();
  });

  it('should start recording when Start button is clicked', async () => {
    const { container } = render(<LiveRecord />);
    const startBtn = screen.getByRole('button', { name: /live.start_recording/i });
    const pauseSlot = container.querySelector('.record-pause-slot');
    expect(pauseSlot?.className).not.toContain('is-open');
    expect(pauseSlot?.getAttribute('aria-hidden')).toBe('true');

    await act(async () => {
      fireEvent.click(startBtn);
      await vi.advanceTimersByTimeAsync(100);
    });

    const stopBtn = screen.getByRole('button', { name: /live.stop/i });
    expect(stopBtn).toBe(startBtn);
    expect(stopBtn.className).toContain('stop');
    expect(pauseSlot?.className).toContain('is-open');
    expect(pauseSlot?.getAttribute('aria-hidden')).toBe('false');
    const { useTranscriptStore } = await import('../../test-utils/transcriptStoreTestUtils');
    expect(useTranscriptStore.getState().isRecording).toBe(true);
    expect(useTranscriptStore.getState().sourceHistoryId).toEqual(expect.any(String));
    expect(mockCreateLiveRecordingDraft).toHaveBeenCalledWith(
      'wav',
      null,
      'system:mic',
      expect.any(String)
    );
  });

  it('shows preparing transition class and toggles pause animation state without remounting primary button', async () => {
    let resolveStart: (() => void) | undefined;
    mockStart.mockImplementationOnce(
      () =>
        new Promise<void>((resolve) => {
          resolveStart = resolve;
        })
    );

    const { container } = render(<LiveRecord />);
    const primaryBtn = screen.getByRole('button', { name: /live.start_recording/i });

    await act(async () => {
      fireEvent.click(primaryBtn);
      await Promise.resolve();
    });

    expect(primaryBtn.className).toContain('is-preparing');
    expect((primaryBtn as HTMLButtonElement).style.opacity).toBe('');

    await act(async () => {
      resolveStart?.();
      await vi.advanceTimersByTimeAsync(100);
    });

    expect(primaryBtn.className).toContain('stop');
    expect(primaryBtn.className).not.toContain('is-preparing');
    expect(primaryBtn.className).not.toContain('is-paused');

    const pauseBtn = screen.getByRole('button', { name: /live.pause/i });
    await act(async () => {
      fireEvent.click(pauseBtn);
      await Promise.resolve();
    });

    expect(primaryBtn.className).toContain('is-paused');
    expect(container.querySelector('.control-button-play-icon')?.className).toContain('is-visible');
    expect(container.querySelector('.control-button-pause-icon')?.className).not.toContain(
      'is-visible'
    );

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.resume/i }));
      await Promise.resolve();
    });

    expect(primaryBtn.className).not.toContain('is-paused');
    expect(container.querySelector('.control-button-pause-icon')?.className).toContain(
      'is-visible'
    );
  });

  it('closes the pause tooltip when recording stops and exposes locked focus slot for agent recording', async () => {
    const { container } = render(<LiveRecord />);

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.start_recording/i }));
      await vi.advanceTimersByTimeAsync(100);
    });

    const pauseBtn = screen.getByRole('button', { name: /live.pause/i });
    fireEvent.focus(pauseBtn);
    expect(screen.getByRole('tooltip').textContent).toBe('live.pause');

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.stop/i }));
      await vi.advanceTimersByTimeAsync(100);
    });

    expect(screen.queryByRole('tooltip')).toBeNull();

    act(() => {
      useTranscriptRuntimeStore.setState({ isAgentRecording: true });
    });

    const lockedSlot = container.querySelector('.record-primary-slot') as HTMLElement | null;
    expect(lockedSlot).not.toBeNull();
    expect(lockedSlot?.className).toContain('is-locked');
    expect(lockedSlot?.getAttribute('tabindex')).toBe('0');
    expect(lockedSlot?.getAttribute('role')).toBe('group');
    expect(lockedSlot?.getAttribute('aria-label')).toBe('live.agent_recording_locked');

    if (lockedSlot) {
      fireEvent.focus(lockedSlot);
    }
    expect(screen.getByRole('tooltip').textContent).toBe('live.agent_recording_locked');

    act(() => {
      useTranscriptRuntimeStore.setState({ isAgentRecording: false });
    });
  });

  it('pauses native recording by flushing the current final segment and blocks later partials until resume', async () => {
    const { useTranscriptStore } = await import('../../test-utils/transcriptStoreTestUtils');
    mockPauseStream.mockImplementationOnce(async () => {
      capturedOnSegment?.({
        id: 'pause-final',
        text: 'Paused final segment',
        start: 0,
        end: 1,
        isFinal: true,
      });
    });

    render(<LiveRecord />);

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.start_recording/i }));
      await Promise.resolve();
    });

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.pause/i }));
      await Promise.resolve();
    });

    expect(mockPauseStream).toHaveBeenCalled();
    expect(useTranscriptStore.getState().isPaused).toBe(true);
    expect(useTranscriptStore.getState().segments).toEqual([
      expect.objectContaining({
        id: 'pause-final',
        text: 'Paused final segment',
        isFinal: true,
      }),
    ]);

    await act(async () => {
      capturedOnSegment?.({
        id: 'should-drop',
        text: 'Should not be accepted while paused',
        start: 1,
        end: 2,
        isFinal: false,
      });
      await Promise.resolve();
    });

    expect(useTranscriptStore.getState().segments).toHaveLength(1);

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.resume/i }));
      await Promise.resolve();
    });

    expect(mockResumeStream).toHaveBeenCalled();
    expect(useTranscriptStore.getState().isPaused).toBe(false);
  });

  it('keeps transcript segment timestamps monotonic across pause and resume', async () => {
    const { useTranscriptStore } = await import('../../test-utils/transcriptStoreTestUtils');
    mockPauseStream.mockImplementationOnce(async () => {
      capturedOnSegment?.({
        id: 'pause-final',
        text: 'Pause final segment',
        start: 0,
        end: 2,
        isFinal: true,
        timestamps: [0, 1],
      });
    });

    render(<LiveRecord />);

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.start_recording/i }));
      await vi.advanceTimersByTimeAsync(2000);
    });

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.pause/i }));
      await Promise.resolve();
    });

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.resume/i }));
      await Promise.resolve();
    });

    await act(async () => {
      capturedOnSegment?.({
        id: 'resume-seg',
        text: 'After resume',
        start: 0,
        end: 0.5,
        isFinal: true,
        timestamps: [0, 0.25],
      });
      await Promise.resolve();
    });

    const resumedSegment = useTranscriptStore
      .getState()
      .segments.find((segment) => segment.id === 'resume-seg');
    expect(resumedSegment).toBeTruthy();
    expect(resumedSegment?.start).toBeGreaterThanOrEqual(2);
    expect(resumedSegment?.start).toBeLessThan(2.2);
    expect(resumedSegment?.end).toBeGreaterThanOrEqual(2.5);
    expect(resumedSegment?.end).toBeLessThan(2.7);
    expect(resumedSegment?.timestamps?.[0]).toBeGreaterThanOrEqual(2);
    expect(resumedSegment?.timestamps?.[0]).toBeLessThan(2.2);
    expect(resumedSegment?.timestamps?.[1]).toBeGreaterThanOrEqual(2.25);
    expect(resumedSegment?.timestamps?.[1]).toBeLessThan(2.45);
  });

  it('excludes paused time from the saved native recording duration', async () => {
    mockPauseStream.mockImplementationOnce(async () => {
      capturedOnSegment?.({
        id: 'duration-final',
        text: 'Duration anchor',
        start: 0,
        end: 1,
        isFinal: true,
      });
    });

    render(<LiveRecord />);

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.start_recording/i }));
      await vi.advanceTimersByTimeAsync(1);
    });

    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.pause/i }));
      await vi.advanceTimersByTimeAsync(1);
    });

    await act(async () => {
      await vi.advanceTimersByTimeAsync(5000);
    });

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.resume/i }));
      await vi.advanceTimersByTimeAsync(1);
    });

    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.stop/i }));
      await vi.advanceTimersByTimeAsync(1);
    });

    expect(mockCompleteLiveRecordingDraft).toHaveBeenCalled();
    const lastCall =
      mockCompleteLiveRecordingDraft.mock.calls[
        mockCompleteLiveRecordingDraft.mock.calls.length - 1
      ];
    const duration = lastCall?.[2];
    expect(duration).toBeGreaterThanOrEqual(2.9);
    expect(duration).toBeLessThan(3.2);
  });

  it('keeps the displayed timer accumulated across pause and resume when using web audio fallback', async () => {
    mockStartNative.mockRejectedValueOnce(new Error('native unavailable'));

    render(<LiveRecord />);

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.start_recording/i }));
      await vi.advanceTimersByTimeAsync(100);
    });

    const timer = screen.getByRole('timer');

    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(timer.textContent).toBe('00:02');

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.pause/i }));
      await vi.advanceTimersByTimeAsync(1);
    });
    expect(timer.textContent).toBe('00:02');

    await act(async () => {
      await vi.advanceTimersByTimeAsync(5000);
    });
    expect(timer.textContent).toBe('00:02');

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.resume/i }));
      await vi.advanceTimersByTimeAsync(1000);
    });
    expect(timer.textContent).toBe('00:03');
  });

  it('syncs the saved history title into the editor after web recording fallback is persisted', async () => {
    const { useTranscriptStore } = await import('../../test-utils/transcriptStoreTestUtils');
    mockStartNative.mockRejectedValueOnce(new Error('native unavailable'));
    let webHistoryId = '';
    mockCreateLiveRecordingDraft
      .mockImplementationOnce(
        (_audioExtension: string, _projectId?: string | null, _icon?: string | null, id?: string) =>
          Promise.resolve(createDraftHandle(id || 'native-fallback-draft', 'wav'))
      )
      .mockImplementationOnce(
        (
          _audioExtension: string,
          _projectId?: string | null,
          _icon?: string | null,
          id?: string
        ) => {
          webHistoryId = id || 'web-history-id';
          return Promise.resolve(createDraftHandle(webHistoryId, 'webm'));
        }
      );
    mockCompleteLiveRecordingDraft.mockImplementationOnce((historyId: string) =>
      Promise.resolve(
        createCompletedHistoryItem(historyId, 'webm', {
          id: historyId,
          title: 'Recording 2026-04-27 09-00-00',
          icon: 'system:mic',
          projectId: null,
        })
      )
    );

    render(<LiveRecord />);

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.start_recording/i }));
      await vi.advanceTimersByTimeAsync(100);
    });

    act(() => {
      useTranscriptStore.setState({
        segments: [{ id: 'web-seg', text: 'Hello web fallback', start: 0, end: 1, isFinal: true }],
      });
    });

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.stop/i }));
      await vi.advanceTimersByTimeAsync(100);
      await Promise.resolve();
    });

    expect(mockCompleteLiveRecordingDraft).toHaveBeenCalledWith(
      webHistoryId,
      expect.any(Array),
      expect.any(Number)
    );
    expect(useTranscriptStore.getState().sourceHistoryId).toEqual(expect.any(String));
    expect(useTranscriptStore.getState().title).toBe('Recording 2026-04-27 09-00-00');
    expect(useTranscriptStore.getState().icon).toBe('system:mic');
  });

  it('keeps web fallback recording active until the live draft is finalized', async () => {
    const { useTranscriptStore } = await import('../../test-utils/transcriptStoreTestUtils');
    mockStartNative.mockRejectedValueOnce(new Error('native unavailable'));
    mockCreateLiveRecordingDraft
      .mockResolvedValueOnce(createDraftHandle('native-fallback-draft', 'wav'))
      .mockResolvedValueOnce(createDraftHandle('web-history-id', 'webm'));

    let resolveComplete: (() => void) | null = null;
    mockCompleteLiveRecordingDraft.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveComplete = () =>
            resolve(
              createCompletedHistoryItem('web-history-id', 'webm', {
                title: 'Recording finalized',
                icon: 'system:mic',
                projectId: null,
              })
            );
        })
    );

    render(<LiveRecord />);

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.start_recording/i }));
      await vi.advanceTimersByTimeAsync(100);
    });

    act(() => {
      useTranscriptStore.setState({
        segments: [{ id: 'web-seg', text: 'Pending finalize', start: 0, end: 1, isFinal: true }],
      });
    });

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.stop/i }));
      await Promise.resolve();
    });

    expect(mockCompleteLiveRecordingDraft).toHaveBeenCalledWith(
      'web-history-id',
      expect.any(Array),
      expect.any(Number)
    );
    expect(useTranscriptStore.getState().isRecording).toBe(true);

    await act(async () => {
      resolveComplete?.();
      await Promise.resolve();
      await vi.advanceTimersByTimeAsync(1);
    });

    expect(useTranscriptStore.getState().isRecording).toBe(false);
  });

  it('should allow recording while caption mode is active', async () => {
    const { useTranscriptStore } = await import('../../test-utils/transcriptStoreTestUtils');
    render(<LiveRecord />);

    // 1. Start Caption
    await act(async () => {
      useTranscriptStore.setState({ isCaptionMode: true });
      await vi.advanceTimersByTimeAsync(100);
    });
    expect(useTranscriptStore.getState().isCaptionMode).toBe(true);
    // 2. Start Recording
    const startBtn = screen.getByRole('button', { name: /live.start_recording/i });
    await act(async () => {
      fireEvent.click(startBtn);
      await vi.advanceTimersByTimeAsync(100);
    });

    expect(useTranscriptStore.getState().isRecording).toBe(true);
    expect(useTranscriptStore.getState().isCaptionMode).toBe(true);
  });

  it('should NOT stop recording when caption mode is toggled OFF', async () => {
    const { useTranscriptStore } = await import('../../test-utils/transcriptStoreTestUtils');

    render(<LiveRecord />);

    // 1. Start Caption
    await act(async () => {
      useTranscriptStore.setState({ isCaptionMode: true });
      await vi.advanceTimersByTimeAsync(100);
    });
    // 2. Start Recording
    const startBtn = screen.getByRole('button', { name: /live.start_recording/i });
    await act(async () => {
      fireEvent.click(startBtn);
      await vi.advanceTimersByTimeAsync(100);
    });

    // 3. Stop Caption
    await act(async () => {
      useTranscriptStore.setState({ isCaptionMode: false });
      await vi.advanceTimersByTimeAsync(100);
    });

    expect(useTranscriptStore.getState().isCaptionMode).toBe(false);
    expect(useTranscriptStore.getState().isRecording).toBe(true); // Should still be true
  });
  it('should toggle recording with Ctrl+Space', async () => {
    const { useTranscriptStore } = await import('../../test-utils/transcriptStoreTestUtils');
    render(<LiveRecord />);

    // Start recording with Ctrl+Space
    await act(async () => {
      fireEvent.keyDown(window, { key: ' ', code: 'Space', ctrlKey: true });
      await vi.advanceTimersByTimeAsync(100);
    });

    expect(screen.getByRole('button', { name: /live.stop/i })).toBeTruthy();
    expect(useTranscriptStore.getState().isRecording).toBe(true);

    // Stop recording with Ctrl+Space
    await act(async () => {
      fireEvent.keyDown(window, { key: ' ', code: 'Space', ctrlKey: true });
      await vi.advanceTimersByTimeAsync(100);
    });

    expect(screen.getByRole('button', { name: /live.start_recording/i })).toBeTruthy();
    expect(useTranscriptStore.getState().isRecording).toBe(false);
  });

  it('should not intercept Space key when focused in an editable element during recording', async () => {
    render(<LiveRecord />);

    // Start recording
    await act(async () => {
      fireEvent.keyDown(window, { key: ' ', code: 'Space', ctrlKey: true });
      await vi.advanceTimersByTimeAsync(100);
    });

    expect(useTranscriptStore.getState().isRecording).toBe(true);
    expect(useTranscriptStore.getState().isPaused).toBe(false);

    // Create and focus an input element
    const input = document.createElement('input');
    input.setAttribute('data-testid', 'test-input');
    document.body.appendChild(input);
    input.focus();

    const inputSpaceEvent = new KeyboardEvent('keydown', {
      key: ' ',
      code: 'Space',
      bubbles: true,
      cancelable: true,
    });
    const dispatched = input.dispatchEvent(inputSpaceEvent);

    expect(dispatched).toBe(true);
    expect(inputSpaceEvent.defaultPrevented).toBe(false);
    expect(mockPauseStream).not.toHaveBeenCalled();
    expect(useTranscriptStore.getState().isPaused).toBe(false);

    input.remove();

    // Press Space without input focus -> should toggle pause
    await act(async () => {
      const windowSpaceEvent = new KeyboardEvent('keydown', {
        key: ' ',
        code: 'Space',
        bubbles: true,
        cancelable: true,
      });
      window.dispatchEvent(windowSpaceEvent);
      expect(windowSpaceEvent.defaultPrevented).toBe(true);
      await vi.advanceTimersByTimeAsync(100);
    });

    expect(mockPauseStream).toHaveBeenCalled();
    expect(useTranscriptStore.getState().isPaused).toBe(true);
  });

  it('reopens onboarding instead of starting recording when no live model is configured', async () => {
    const { useTranscriptStore } = await import('../../test-utils/transcriptStoreTestUtils');
    const { useConfigStore } = await import('../../stores/configStore');
    act(() => {
      useConfigStore.setState({
        config: {
          ...useConfigStore.getState().config,
          streamingModelPath: '',
          batchModelPath: '',
        },
      });
    });

    render(<LiveRecord />);
    const startBtn = screen.getByRole('button', { name: /live.start_recording/i });

    await act(async () => {
      fireEvent.click(startBtn);
      await vi.advanceTimersByTimeAsync(50);
    });

    expect(useTranscriptStore.getState().isRecording).toBe(false);
    expect(useOnboardingStore.getState().isOpen).toBe(true);
    expect(useOnboardingStore.getState().currentStep).toBe('models');
  });

  it('should mute system audio when recording starts if configured', async () => {
    const { useConfigStore } = await import('../../stores/configStore');

    // Enable mute setting
    act(() => {
      useConfigStore.setState({
        config: {
          ...useConfigStore.getState().config,
          streamingModelPath: '/path/to/model',
          batchModelPath: '/path/to/model',
          muteDuringRecording: true,
        },
      });
    });

    render(<LiveRecord />);
    const startBtn = screen.getByRole('button', { name: /live.start_recording/i });

    await act(async () => {
      fireEvent.click(startBtn);
      await vi.advanceTimersByTimeAsync(100);
    });

    expect(mockInvoke).toHaveBeenCalledWith('set_system_audio_mute', { mute: true });

    // Stop recording
    const stopBtn = screen.getByRole('button', { name: /live.stop/i });
    await act(async () => {
      fireEvent.click(stopBtn);
      await vi.advanceTimersByTimeAsync(100);
    });

    expect(mockInvoke).toHaveBeenCalledWith('set_system_audio_mute', { mute: false });
  });

  it('should process final segment emitted during softStop', async () => {
    // Mock softStop to emit a final segment
    mockSoftStop.mockImplementation(async () => {
      if (capturedOnSegment) {
        // Simulate waiting time
        await new Promise((resolve) => setTimeout(resolve, 100));

        // Emit final segment
        capturedOnSegment({
          id: 'final-seg',
          text: 'Final segment text',
          start: 0,
          end: 1,
          isFinal: true,
        });
      }
    });

    render(<LiveRecord />);
    const startBtn = screen.getByRole('button', { name: /live.start_recording/i });

    await act(async () => {
      fireEvent.click(startBtn);
      await vi.advanceTimersByTimeAsync(100);
    });

    expect(capturedOnSegment).toBeTruthy();

    // Emit an initial segment
    await act(async () => {
      capturedOnSegment({
        id: 'seg1',
        text: 'Hello',
        start: 0,
        end: 0.5,
        isFinal: false,
      });
    });

    const { useTranscriptStore } = await import('../../test-utils/transcriptStoreTestUtils');
    expect(useTranscriptStore.getState().segments).toHaveLength(1);

    // Stop recording
    const stopBtn = screen.getByRole('button', { name: /live.stop/i });
    await act(async () => {
      fireEvent.click(stopBtn);
      // softStop will wait 100ms then emit final segment
      await vi.advanceTimersByTimeAsync(200);
    });

    // Verify final segment is present
    const segments = useTranscriptStore.getState().segments;
    const lastSegment = segments[segments.length - 1];

    expect(mockSoftStop).toHaveBeenCalled();
    expect(lastSegment.text).toBe('Final segment text');
  });

  it('returns to start state without mutating controller-owned recordingSessionId when isRecording transitions to false externally', async () => {
    render(<LiveRecord />);
    const startBtn = screen.getByRole('button', { name: /live.start_recording/i });

    await act(async () => {
      fireEvent.click(startBtn);
      await vi.advanceTimersByTimeAsync(100);
    });

    expect(useTranscriptStore.getState().isRecording).toBe(true);
    const activeRecSessionId = useTranscriptStore.getState().recordingSessionId;
    expect(activeRecSessionId).toBeTruthy();
    expect(screen.getByRole('button', { name: /live.stop/i })).toBeTruthy();

    // External raw isRecording toggle without going through stopRecording(): UI resets without
    // prematurely clearing controller-owned recordingSessionId while archiving may still be running
    await act(async () => {
      useTranscriptStore.setState({ isRecording: false, isPaused: false });
      await vi.advanceTimersByTimeAsync(50);
    });

    expect(screen.getByRole('button', { name: /live.start_recording/i })).toBeTruthy();
    expect(useTranscriptStore.getState().recordingSessionId).toBe(activeRecSessionId);
  });

  it('only handles Space pause/resume in Create Live mode while Ctrl+Space switches to Create Live on start', async () => {
    render(<LiveRecord />);

    // Start from Projects mode via Ctrl+Space -> should switch to Create -> Live and start recording
    await act(async () => {
      useTranscriptStore.setState({ mode: 'projects', ingestionFocus: 'batch' });
      fireEvent.keyDown(window, { key: ' ', code: 'Space', ctrlKey: true });
      await vi.advanceTimersByTimeAsync(100);
    });

    expect(useTranscriptStore.getState().mode).toBe('create');
    expect(useTranscriptStore.getState().ingestionFocus).toBe('live');
    expect(useTranscriptStore.getState().isRecording).toBe(true);

    // Switch to Projects mode while recording continues -> Space must NOT pause recording
    await act(async () => {
      useTranscriptStore.setState({ mode: 'projects' });
      window.dispatchEvent(
        new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true, cancelable: true })
      );
      await vi.advanceTimersByTimeAsync(50);
    });
    expect(mockPauseStream).not.toHaveBeenCalled();

    // Switch to Create -> Batch while recording continues -> Space must NOT pause recording
    await act(async () => {
      useTranscriptStore.setState({ mode: 'create', ingestionFocus: 'batch' });
      window.dispatchEvent(
        new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true, cancelable: true })
      );
      await vi.advanceTimersByTimeAsync(50);
    });
    expect(mockPauseStream).not.toHaveBeenCalled();

    // Return to Create -> Live -> Space now toggles pause
    await act(async () => {
      useTranscriptStore.setState({ mode: 'create', ingestionFocus: 'live' });
      window.dispatchEvent(
        new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true, cancelable: true })
      );
      await vi.advanceTimersByTimeAsync(50);
    });
    expect(mockPauseStream).toHaveBeenCalledTimes(1);

    // Stopping via Ctrl+Space keeps the current tab instead of forcing Create
    await act(async () => {
      useTranscriptStore.setState({ mode: 'projects' });
      fireEvent.keyDown(window, { key: ' ', code: 'Space', ctrlKey: true });
      await vi.advanceTimersByTimeAsync(100);
    });
    expect(useTranscriptStore.getState().isRecording).toBe(false);
    expect(useTranscriptStore.getState().mode).toBe('projects');
  });

  function configurePolish() {
    const settings = addLlmModel(undefined, { provider: 'local', model: 'test.gguf' });
    useConfigStore.setState({
      config: {
        ...useConfigStore.getState().config,
        llmSettings: setFeatureModelSelection(settings, 'polish', settings.modelOrder[0]),
      },
    });
  }

  it('isolates live recording project, auto-polish pipeline, and persistence across mid-recording activeProjectId switches', async () => {
    configurePolish();
    const polishSpy = vi.spyOn(polishService, 'polishSegmentsWithConfig').mockResolvedValue([]);
    const setActiveProjectSpy = vi.fn().mockResolvedValue(undefined);

    useConfigStore.setState({
      config: {
        ...useConfigStore.getState().config,
        polishPresetId: 'clean',
      },
    });
    useProjectStore.setState({
      activeProjectId: 'proj-a',
      setActiveProjectId: setActiveProjectSpy,
      projects: [
        {
          id: 'proj-a',
          name: 'Project A',
          createdAt: 1,
          updatedAt: 1,
          pipeline: {
            ...DEFAULT_PROJECT_PIPELINE,
            enabled: true,
            autoPolish: true,
            autoPolishFrequency: 1,
            polishPresetId: 'formal',
          },
        },
        {
          id: 'proj-b',
          name: 'Project B',
          createdAt: 2,
          updatedAt: 2,
          pipeline: {
            ...DEFAULT_PROJECT_PIPELINE,
            enabled: true,
            autoPolish: false,
            polishPresetId: 'verbatim',
          },
        },
      ],
    });

    let recordingHistoryId = '';
    mockCreateLiveRecordingDraft.mockImplementationOnce(
      (_audioExtension: string, _projectId?: string | null, _icon?: string | null, id?: string) => {
        recordingHistoryId = id || 'rec-proj-a';
        return Promise.resolve(createDraftHandle(recordingHistoryId, 'wav'));
      }
    );
    mockCompleteLiveRecordingDraft.mockImplementationOnce((historyId: string) =>
      Promise.resolve(
        createCompletedHistoryItem(historyId, 'wav', {
          id: historyId,
          title: 'Recording A',
          projectId: 'proj-a',
        })
      )
    );

    render(<LiveRecord />);

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.start_recording/i }));
      await vi.advanceTimersByTimeAsync(100);
    });

    expect(mockCreateLiveRecordingDraft).toHaveBeenCalledWith(
      'wav',
      'proj-a',
      'system:mic',
      recordingHistoryId
    );
    expect(useCanonicalTranscriptStore.getState().sessions[recordingHistoryId]?.projectId).toBe(
      'proj-a'
    );

    // Switch activeProjectId to Project B mid-recording
    act(() => {
      useProjectStore.setState({ activeProjectId: 'proj-b' });
    });

    // Emit final segment -> auto-polish must still use Project A's frozen pipeline ('formal')
    act(() => {
      capturedOnSegment?.({
        id: 'seg-a-1',
        text: 'Hello from project A',
        start: 0,
        end: 1,
        isFinal: true,
      });
    });

    expect(polishSpy).toHaveBeenCalledWith(
      expect.objectContaining({ polishPresetId: 'formal' }),
      expect.arrayContaining([expect.objectContaining({ id: 'seg-a-1' })]),
      expect.any(Function),
      undefined,
      expect.objectContaining({ signal: expect.any(AbortSignal) })
    );

    // Stop recording -> saves under Project A without overwriting activeProjectId ('proj-b')
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.stop/i }));
      await vi.advanceTimersByTimeAsync(100);
      await Promise.resolve();
    });

    expect(mockCompleteLiveRecordingDraft).toHaveBeenCalledWith(
      recordingHistoryId,
      expect.any(Array),
      expect.any(Number)
    );
    expect(setActiveProjectSpy).not.toHaveBeenCalled();
    expect(useProjectStore.getState().activeProjectId).toBe('proj-b');
    polishSpy.mockRestore();
  });

  it('continues the old recording pipeline and saves its translations after a new recording starts', async () => {
    const execute = vi
      .spyOn(pipelineExecutionEngine, 'execute')
      .mockResolvedValue({ segments: [] });
    const commit = vi
      .spyOn(useHistoryStore.getState(), 'commitSystemTranscriptUpdate')
      .mockImplementation(async (id, segments) => {
        useCanonicalTranscriptStore.getState().setSegmentsForHistory(id, segments);
        return createCompletedHistoryItem(id);
      });
    const initialConfig = useConfigStore.getState().config;
    useProjectStore.setState({
      activeProjectId: 'old-project',
      projects: [
        {
          id: 'old-project',
          name: 'Old',
          createdAt: 1,
          updatedAt: 1,
          pipeline: {
            ...DEFAULT_PROJECT_PIPELINE,
            enabled: true,
            autoTranslate: true,
            targetLanguage: 'ja',
          },
        },
      ],
    });
    mockStopNativeCapture.mockImplementation(async () => '/mock/audio.wav');
    mockSoftStop.mockResolvedValue(undefined);
    render(<LiveRecord />);
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.start_recording/i }));
      await vi.advanceTimersByTimeAsync(100);
    });
    const oldId = useCanonicalTranscriptStore.getState().recordingSessionId!;
    act(() =>
      capturedOnSegment({ id: 'same-id', text: 'Old text', start: 0, end: 1, isFinal: true })
    );
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.stop/i }));
      await vi.advanceTimersByTimeAsync(100);
    });
    expect(useCanonicalTranscriptStore.getState().recordingSessionId).toBeNull();
    expect(execute).not.toHaveBeenCalled();
    act(() => {
      useConfigStore.setState({ config: { ...initialConfig, translationLanguage: 'fr' } });
      useProjectStore.setState({ activeProjectId: 'next-project' });
    });
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.start_recording/i }));
      await vi.advanceTimersByTimeAsync(100);
    });
    const nextId = useCanonicalTranscriptStore.getState().recordingSessionId!;
    expect(nextId).not.toBe(oldId);
    act(() =>
      capturedOnSegment({ id: 'same-id', text: 'New text', start: 0, end: 2, isFinal: true })
    );
    await act(async () => {
      emitRecordingEvent(oldId, {
        stage: 'enrichment',
        update: {
          removeIds: [],
          upsertSegments: [
            {
              id: 'same-id',
              text: 'Old text',
              start: 0,
              end: 1,
              isFinal: true,
              translation: '旧翻译',
            },
          ],
        },
      });
      completeRecordingTranslations(oldId);
      await vi.advanceTimersByTimeAsync(100);
    });
    expect(commit).toHaveBeenCalledWith(
      oldId,
      expect.arrayContaining([expect.objectContaining({ text: 'Old text', translation: '旧翻译' })])
    );
    expect(execute).toHaveBeenCalledWith(
      expect.objectContaining({
        historyId: oldId,
        sessionId: oldId,
        projectId: 'old-project',
        pipeline: expect.objectContaining({ targetLanguage: 'ja' }),
        globalConfig: expect.objectContaining({
          translationLanguage: initialConfig.translationLanguage,
        }),
      })
    );
    expect(useCanonicalTranscriptStore.getState().sessions[nextId].segments[0]).toMatchObject({
      text: 'New text',
    });
    expect(
      useCanonicalTranscriptStore.getState().sessions[nextId].segments[0].translation
    ).toBeUndefined();
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.stop/i }));
      await vi.advanceTimersByTimeAsync(100);
      completeRecordingTranslations(nextId);
    });
    execute.mockRestore();
    commit.mockRestore();
  });

  it('keeps a cleared transcript empty when the old recording translation finishes', async () => {
    const commit = vi
      .spyOn(useHistoryStore.getState(), 'commitSystemTranscriptUpdate')
      .mockImplementation(async (id, segments) => {
        useCanonicalTranscriptStore.getState().setSegmentsForHistory(id, segments);
        return createCompletedHistoryItem(id);
      });
    mockStopNativeCapture.mockImplementation(async () => '/mock/audio.wav');
    mockSoftStop.mockResolvedValue(undefined);
    render(<LiveRecord />);
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.start_recording/i }));
      await vi.advanceTimersByTimeAsync(100);
    });
    const oldId = useCanonicalTranscriptStore.getState().recordingSessionId!;
    const segment = { id: 'removed', text: 'Old text', start: 0, end: 1, isFinal: true };
    act(() => capturedOnSegment(segment));
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.stop/i }));
      await vi.advanceTimersByTimeAsync(100);
    });
    act(() => useCanonicalTranscriptStore.getState().setSegmentsForHistory(oldId, []));
    await act(async () => {
      emitRecordingEvent(oldId, {
        stage: 'enrichment',
        update: {
          removeIds: [],
          upsertSegments: [{ ...segment, translation: 'Late translation' }],
        },
      });
      completeRecordingTranslations(oldId);
      await vi.advanceTimersByTimeAsync(100);
    });
    expect(commit).not.toHaveBeenCalled();
    expect(useCanonicalTranscriptStore.getState().sessions[oldId].segments).toEqual([]);
    commit.mockRestore();
  });

  it('merges translations that arrive after the stop promise resolves', async () => {
    const commit = vi
      .spyOn(useHistoryStore.getState(), 'commitSystemTranscriptUpdate')
      .mockImplementation(async (id, segments) => {
        useCanonicalTranscriptStore.getState().setSegmentsForHistory(id, segments);
        return createCompletedHistoryItem(id);
      });
    mockStopNativeCapture.mockImplementation(async () => '/mock/audio.wav');
    mockSoftStop.mockResolvedValue(undefined);
    render(<LiveRecord />);
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.start_recording/i }));
      await vi.advanceTimersByTimeAsync(100);
    });
    const sessionId = useCanonicalTranscriptStore.getState().recordingSessionId!;
    act(() => capturedOnSegment({ id: 'late-1', text: 'Hello', start: 0, end: 1, isFinal: true }));
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.stop/i }));
      await vi.advanceTimersByTimeAsync(100);
    });
    expect(commit).not.toHaveBeenCalled();
    await act(async () => {
      emitRecordingEvent(sessionId, {
        stage: 'enrichment',
        update: {
          removeIds: [],
          upsertSegments: [
            { id: 'late-1', text: 'Hello', start: 0, end: 1, isFinal: true, translation: '你好' },
          ],
        },
      });
      completeRecordingTranslations(sessionId);
      await vi.advanceTimersByTimeAsync(100);
    });
    expect(commit).toHaveBeenCalledWith(
      sessionId,
      expect.arrayContaining([expect.objectContaining({ id: 'late-1', translation: '你好' })])
    );
    commit.mockRestore();
  });

  it('persists every translation when the backend announces a drain longer than thirty seconds', async () => {
    const commit = vi
      .spyOn(useHistoryStore.getState(), 'commitSystemTranscriptUpdate')
      .mockImplementation(async (id, segments) => {
        useCanonicalTranscriptStore.getState().setSegmentsForHistory(id, segments);
        return createCompletedHistoryItem(id);
      });
    mockStopNativeCapture.mockImplementation(async () => '/mock/audio.wav');
    mockSoftStop.mockResolvedValue(undefined);
    render(<LiveRecord />);
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.start_recording/i }));
      await vi.advanceTimersByTimeAsync(100);
    });
    const sessionId = useCanonicalTranscriptStore.getState().recordingSessionId!;
    const segments = Array.from({ length: 8 }, (_, index) => ({
      id: `slow-${index}`,
      text: 'Hello',
      start: index,
      end: index + 1,
      isFinal: true,
    }));
    act(() => {
      for (const segment of segments) capturedOnSegment(segment);
    });
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.stop/i }));
      await vi.advanceTimersByTimeAsync(100);
      emitRecordingEvent(sessionId, { stage: 'background_started', timeoutMs: 42_000 });
    });
    for (const segment of segments) {
      await act(async () => {
        await vi.advanceTimersByTimeAsync(4_000);
        emitRecordingEvent(sessionId, {
          stage: 'catchup_translation',
          update: { removeIds: [], upsertSegments: [{ ...segment, translation: '你好' }] },
        });
      });
    }
    await act(async () => {
      completeRecordingTranslations(sessionId);
      await vi.advanceTimersByTimeAsync(100);
    });
    expect(commit).toHaveBeenCalledWith(
      sessionId,
      segments.map((segment) => expect.objectContaining({ id: segment.id, translation: '你好' }))
    );
    commit.mockRestore();
  });

  it('translates the polished text once and ignores stale original translations during save', async () => {
    configurePolish();
    const translate = vi
      .spyOn(translationService, 'translateSegmentsWithConfig')
      .mockResolvedValue([{ id: 'polish-1', translation: 'Polished translation' }]);
    const commit = vi
      .spyOn(useHistoryStore.getState(), 'commitSystemTranscriptUpdate')
      .mockImplementation(async (id, segments) => {
        useCanonicalTranscriptStore.getState().setSegmentsForHistory(id, segments);
        return createCompletedHistoryItem(id);
      });
    const execute = vi
      .spyOn(pipelineExecutionEngine, 'execute')
      .mockResolvedValue({ segments: [] });
    const polish = vi
      .spyOn(polishService, 'polishSegmentsWithConfig')
      .mockImplementation(async (_config, segments, onChunk) => {
        onChunk?.(segments.map((segment) => ({ ...segment, text: 'Hello, polished.' })));
        return [];
      });
    useProjectStore.setState({
      activeProjectId: 'polish-project',
      projects: [
        {
          id: 'polish-project',
          name: 'Polish',
          createdAt: 1,
          updatedAt: 1,
          pipeline: {
            ...DEFAULT_PROJECT_PIPELINE,
            enabled: true,
            autoPolish: true,
            autoTranslate: true,
            autoPolishFrequency: 1,
          },
        },
      ],
    });
    mockStopNativeCapture.mockImplementation(async () => '/mock/audio.wav');
    mockSoftStop.mockResolvedValue(undefined);
    render(<LiveRecord />);
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.start_recording/i }));
      await vi.advanceTimersByTimeAsync(100);
    });
    const sessionId = useCanonicalTranscriptStore.getState().recordingSessionId!;
    act(() =>
      capturedOnSegment({ id: 'polish-1', text: 'Hello', start: 0, end: 1, isFinal: true })
    );
    // No preview request is sent for the original ASR text.
    expect(useCanonicalTranscriptStore.getState().sessions[sessionId].segments[0].text).toBe(
      'Hello, polished.'
    );
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.stop/i }));
      await vi.advanceTimersByTimeAsync(100);
    });
    await act(async () => {
      emitRecordingEvent(sessionId, {
        stage: 'enrichment',
        update: {
          removeIds: [],
          upsertSegments: [
            { id: 'polish-1', text: 'Hello', start: 0, end: 1, isFinal: true, translation: '你好' },
          ],
        },
      });
      completeRecordingTranslations(sessionId);
      await vi.advanceTimersByTimeAsync(100);
    });
    expect(translate).toHaveBeenCalledTimes(1);
    expect(translate.mock.calls[0][1][0].text).toBe('Hello, polished.');
    expect(polish).toHaveBeenCalledTimes(1);
    expect(execute).toHaveBeenCalledWith(
      expect.objectContaining({
        streamingProcessed: true,
        segments: expect.arrayContaining([
          expect.objectContaining({
            id: 'polish-1',
            text: 'Hello, polished.',
            translation: 'Polished translation',
          }),
        ]),
      })
    );
    translate.mockRestore();
    polish.mockRestore();
    execute.mockRestore();
    commit.mockRestore();
  });

  it('honors mid-recording updates to session pipelineSnapshot during post-processing', async () => {
    const executeSpy = vi
      .spyOn(pipelineExecutionEngine, 'execute')
      .mockResolvedValue({ segments: [] });

    useConfigStore.setState({
      config: {
        ...useConfigStore.getState().config,
      },
    });
    useProjectStore.setState({
      activeProjectId: 'proj-a',
      projects: [
        {
          id: 'proj-a',
          name: 'Project A',
          createdAt: 1,
          updatedAt: 1,
          pipeline: {
            ...DEFAULT_PROJECT_PIPELINE,
            enabled: true,
            autoTranslate: true,
            targetLanguage: 'ja',
          },
        },
      ],
    });

    let recordingHistoryId = '';
    mockCreateLiveRecordingDraft.mockImplementationOnce(
      (_audioExtension: string, _projectId?: string | null, _icon?: string | null, id?: string) => {
        recordingHistoryId = id || 'rec-proj-a';
        return Promise.resolve(createDraftHandle(recordingHistoryId, 'wav'));
      }
    );
    mockCompleteLiveRecordingDraft.mockImplementationOnce((historyId: string) =>
      Promise.resolve(
        createCompletedHistoryItem(historyId, 'wav', {
          id: historyId,
          title: 'Recording A',
          projectId: 'proj-a',
        })
      )
    );

    render(<LiveRecord />);

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.start_recording/i }));
      await vi.advanceTimersByTimeAsync(100);
    });

    act(() => {
      capturedOnSegment?.({
        id: 'seg-1',
        text: 'Segment 1',
        start: 0,
        end: 1,
        isFinal: true,
      });
    });

    act(() => {
      const currentSnapshot =
        useCanonicalTranscriptStore.getState().sessions[recordingHistoryId]?.pipelineSnapshot;
      if (currentSnapshot) {
        useCanonicalTranscriptStore
          .getState()
          .setSessionProjectContext(recordingHistoryId, 'proj-a', {
            ...currentSnapshot,
            targetLanguage: 'fr',
          });
      }
    });

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /live.stop/i }));
      await vi.advanceTimersByTimeAsync(100);
      await Promise.resolve();
    });

    expect(executeSpy).toHaveBeenCalledWith(
      expect.objectContaining({
        pipeline: expect.objectContaining({
          targetLanguage: 'fr',
        }),
      })
    );

    executeSpy.mockRestore();
  });
});
