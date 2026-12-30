import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { generateAiTitle } from '../../../services/aiRenameService';
import { DEFAULT_CONFIG } from '../../../stores/configStore';
import { useEmbyHistoryStore } from '../../../stores/embyHistoryStore';
import { useTranscriptStore } from '../../../test-utils/transcriptStoreTestUtils';
import { TranscriptWorkbench } from '../TranscriptWorkbench';

const mockUpdateItemMeta = vi.fn();
const mockResyncMediaServerSubtitles = vi.hoisted(() => vi.fn());
const mockHistoryItems = vi.hoisted(() => ({ current: [] as any[] }));
const mockTCalls = vi.hoisted(() => [] as Array<[string, Record<string, unknown> | undefined]>);

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => {
      mockTCalls.push([key, opts]);
      return key;
    },
  }),
  initReactI18next: {
    type: '3rdParty',
    init: () => undefined,
  },
}));

vi.mock('../../../stores/historyStore', () => ({
  useHistoryStore: (
    selector: (state: { items: any[]; updateItemMeta: typeof mockUpdateItemMeta }) => unknown
  ) =>
    selector({
      items: mockHistoryItems.current,
      updateItemMeta: mockUpdateItemMeta,
    }),
}));

vi.mock('../../Icons', () => ({
  CloseIcon: () => <span data-testid="icon-close" />,
  SummaryIcon: () => <span data-testid="icon-summary" />,
  EditIcon: () => <span data-testid="icon-edit" />,
  MicIcon: () => <span data-testid="icon-mic" />,
  FileTextIcon: () => <span data-testid="icon-file-text" />,
  FolderIcon: () => <span data-testid="icon-folder" />,
  CodeIcon: () => <span data-testid="icon-code" />,
}));

vi.mock('../../ErrorBoundary', () => ({
  ErrorBoundary: ({ children }: { children: any }) => <>{children}</>,
}));

vi.mock('../TranscriptEditor', () => ({
  TranscriptEditor: () => <div>TranscriptEditor</div>,
}));

vi.mock('../../AudioPlayer', () => ({
  AudioPlayer: () => <div>AudioPlayer</div>,
}));

vi.mock('../TranscriptSummaryPanel', () => ({
  TranscriptSummaryPanel: () => null,
}));

vi.mock('../TranscriptSpeakerReviewPanel', () => ({
  TranscriptSpeakerReviewPanel: ({ isOpen }: { isOpen: boolean }) =>
    isOpen ? <div>TranscriptSpeakerReviewPanel</div> : null,
}));

vi.mock('../TranscriptVersionPanel', () => ({
  TranscriptVersionPanel: ({ isOpen }: { isOpen: boolean }) =>
    isOpen ? <div>TranscriptVersionPanel</div> : null,
}));

vi.mock('../../RenameModal', () => ({
  RenameModal: ({
    isOpen,
    resetIconValue,
    initialTitle,
    onRename,
    onAiAction,
  }: {
    isOpen: boolean;
    resetIconValue?: string;
    initialTitle: string;
    onRename: (title: string, icon?: string) => void;
    onAiAction?: () => Promise<string>;
  }) =>
    isOpen ? (
      <div data-reset-icon={resetIconValue ?? ''}>
        RenameModal
        <button type="button" onClick={() => onRename(initialTitle, undefined)}>
          ClearIconAndSave
        </button>
        <button type="button" onClick={() => void onAiAction?.()}>
          GenerateAiTitle
        </button>
      </div>
    ) : null,
}));

vi.mock('../../PolishButton', () => ({
  PolishButton: ({ className = '' }: { className?: string }) => (
    <button type="button" className={className} aria-label="PolishButton">
      PolishButton
    </button>
  ),
}));

vi.mock('../../TranslateButton', () => ({
  TranslateButton: ({ className = '' }: { className?: string }) => (
    <button type="button" className={className} aria-label="TranslateButton">
      TranslateButton
    </button>
  ),
}));

vi.mock('../../ExportButton', () => ({
  ExportButton: ({ className = '' }: { className?: string }) => (
    <button type="button" className={className} aria-label="ExportButton">
      ExportButton
    </button>
  ),
}));

vi.mock('../../../services/aiRenameService', () => ({
  generateAiTitle: vi.fn().mockResolvedValue('AI Title'),
}));

vi.mock('../../../services/mediaServer/mediaServerService', async (importOriginal) => {
  const actual =
    await importOriginal<typeof import('../../../services/mediaServer/mediaServerService')>();
  return {
    ...actual,
    resyncMediaServerSubtitles: mockResyncMediaServerSubtitles,
  };
});

describe('TranscriptWorkbench', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockTCalls.length = 0;
    mockResyncMediaServerSubtitles.mockResolvedValue(undefined);
    useEmbyHistoryStore.setState({ contexts: {} });
    mockHistoryItems.current = [];
    useTranscriptStore.setState({
      segments: [{ id: 'seg-1', start: 0, end: 1, text: 'Hello', isFinal: true }],
      audioUrl: null,
      config: DEFAULT_CONFIG,
      title: 'Transcript Title',
      icon: null,
      sourceHistoryId: null,
      mode: 'create',
      ingestionFocus: 'live',
      isRecording: false,
      isPaused: false,
    });
  });

  it('keeps rename and close available when no recording session is active', async () => {
    const onClose = vi.fn();
    render(<TranscriptWorkbench onClose={onClose} />);

    const renameButton = screen.getByRole('button', { name: 'common.rename' });
    const closeButton = screen.getByRole('button', { name: 'common.close' });

    expect(renameButton.hasAttribute('disabled')).toBe(false);
    expect(closeButton.hasAttribute('disabled')).toBe(false);

    await act(async () => {
      fireEvent.click(renameButton);
    });

    screen.getByText('RenameModal');

    await act(async () => {
      fireEvent.click(closeButton);
    });

    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('renders polish, translate, export, and close in the detail header action group', () => {
    const { container } = render(<TranscriptWorkbench onClose={() => undefined} />);

    const actionGroup = container.querySelector('.projects-detail-header-actions');
    expect(actionGroup).not.toBeNull();

    const actionLabels = Array.from(actionGroup?.querySelectorAll('button') || []).map(
      (button) => button.getAttribute('aria-label') || button.textContent || ''
    );

    expect(actionLabels).toEqual([
      'PolishButton',
      'TranslateButton',
      'ExportButton',
      'common.close',
    ]);
  });

  it('opens the version panel for saved transcript records', async () => {
    useTranscriptStore.setState({ sourceHistoryId: 'history-a' });
    render(<TranscriptWorkbench onClose={() => undefined} />);

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'versions.title' }));
    });

    screen.getByText('TranscriptVersionPanel');
  });

  it('opens the speaker review panel from the detail header', async () => {
    render(<TranscriptWorkbench onClose={() => undefined} />);

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'editor.speaker_review_title' }));
    });

    screen.getByText('TranscriptSpeakerReviewPanel');
  });

  it('uses the saved batch history type as the default icon while projects mode is active', () => {
    mockHistoryItems.current = [
      {
        id: 'history-batch',
        type: 'batch',
        status: 'complete',
      },
    ];
    useTranscriptStore.setState({
      sourceHistoryId: 'history-batch',
      mode: 'projects',
      icon: null,
    });

    render(<TranscriptWorkbench onClose={() => undefined} />);

    screen.getByTestId('icon-file-text');
    expect(screen.queryByTestId('icon-mic')).toBeNull();
  });

  it('disables rename and close while recording is active', async () => {
    const onClose = vi.fn();
    useTranscriptStore.setState({
      isRecording: true,
      isPaused: false,
    });

    render(<TranscriptWorkbench onClose={onClose} />);

    const renameButton = screen.getByRole('button', { name: 'common.rename' });
    const closeButton = screen.getByRole('button', { name: 'common.close' });
    const polishButton = screen.getByRole('button', { name: 'PolishButton' });
    const translateButton = screen.getByRole('button', { name: 'TranslateButton' });
    const exportButton = screen.getByRole('button', { name: 'ExportButton' });

    expect(renameButton.hasAttribute('disabled')).toBe(true);
    expect(closeButton.hasAttribute('disabled')).toBe(true);
    expect(polishButton.hasAttribute('disabled')).toBe(false);
    expect(translateButton.hasAttribute('disabled')).toBe(false);
    expect(exportButton.hasAttribute('disabled')).toBe(false);

    await act(async () => {
      fireEvent.click(renameButton);
      fireEvent.click(closeButton);
    });

    expect(screen.queryByText('RenameModal')).toBeNull();
    expect(onClose).not.toHaveBeenCalled();
  });

  it('keeps rename and close disabled while the recording session is paused', async () => {
    const onClose = vi.fn();
    useTranscriptStore.setState({
      isRecording: true,
      isPaused: true,
    });

    render(<TranscriptWorkbench onClose={onClose} />);

    const renameButton = screen.getByRole('button', { name: 'common.rename' });
    const closeButton = screen.getByRole('button', { name: 'common.close' });

    expect(renameButton.hasAttribute('disabled')).toBe(true);
    expect(closeButton.hasAttribute('disabled')).toBe(true);

    await act(async () => {
      fireEvent.click(renameButton);
      fireEvent.click(closeButton);
    });

    expect(screen.queryByText('RenameModal')).toBeNull();
    expect(onClose).not.toHaveBeenCalled();
  });

  it('automatically closes the rename modal when recording starts', async () => {
    render(<TranscriptWorkbench onClose={() => undefined} />);

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'common.rename' }));
    });

    screen.getByText('RenameModal');

    await act(async () => {
      useTranscriptStore.setState({
        isRecording: true,
        isPaused: false,
      });
    });

    expect(screen.queryByText('RenameModal')).toBeNull();
    expect(screen.getByRole('button', { name: 'common.rename' }).hasAttribute('disabled')).toBe(
      true
    );
  });

  it('allows rename and close on non-recording sessions even during background recording', async () => {
    const onClose = vi.fn();
    useTranscriptStore.setState({
      isRecording: true,
      recordingSessionId: 'background-rec-123',
      activeSessionId: 'hist-viewing-456',
      sourceHistoryId: 'hist-viewing-456',
      segments: [{ id: 'seg-1', start: 0, end: 1, text: 'Completed notes', isFinal: true }],
    });

    render(<TranscriptWorkbench onClose={onClose} />);

    const renameButton = screen.getByRole('button', { name: 'common.rename' });
    const closeButton = screen.getByRole('button', { name: 'common.close' });

    expect(renameButton.hasAttribute('disabled')).toBe(false);
    expect(closeButton.hasAttribute('disabled')).toBe(false);

    await act(async () => {
      fireEvent.click(closeButton);
    });

    expect(onClose).toHaveBeenCalledTimes(1);
  });
  it('synchronizes fallback title and icon for recording items in projects mode', () => {
    mockHistoryItems.current = [
      {
        id: 'rec-1',
        type: 'recording',
        title: '',
      },
    ];
    useTranscriptStore.setState({
      mode: 'projects',
      sourceHistoryId: 'rec-1',
      title: '',
    });

    render(<TranscriptWorkbench onClose={vi.fn()} />);

    expect(screen.getByText('panel.live_record')).toBeDefined();
    expect(screen.getByTestId('icon-mic')).toBeDefined();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('synchronizes fallback title and icon for batch items in projects mode', () => {
    mockHistoryItems.current = [
      {
        id: 'batch-1',
        type: 'batch',
        title: '',
      },
    ];
    useTranscriptStore.setState({
      mode: 'projects',
      sourceHistoryId: 'batch-1',
      title: '',
    });

    render(<TranscriptWorkbench onClose={vi.fn()} />);

    expect(screen.getByText('panel.batch_import')).toBeDefined();
    expect(screen.getByTestId('icon-file-text')).toBeDefined();
  });

  it('renders the persisted media server icon and uses a compact ghost icon button for resync', async () => {
    vi.useFakeTimers();
    useEmbyHistoryStore.getState().setContext('media-hist-1', {
      serverId: 'srv-jf',
      serverType: 'jellyfin',
      serverUrl: 'http://localhost:8096',
      itemId: 'item-1',
      itemName: 'Very Long Episode Title',
      audioStreamIndex: 1,
      subtitleMode: 'bilingual',
      targetLanguage: 'zh-CN',
      overwriteExistingExternal: true,
    });
    useTranscriptStore.setState({
      sourceHistoryId: 'media-hist-1',
      title: 'Very Long Episode Title',
      icon: 'system:jellyfin',
    });

    const { container } = render(<TranscriptWorkbench onClose={vi.fn()} />);

    expect(screen.getByTestId('media-server-header-icon')).toBeDefined();
    expect(screen.queryByTestId('icon-file-text')).toBeNull();
    expect(screen.queryByText('Jellyfin')).toBeNull();
    expect(screen.queryByText('Emby')).toBeNull();

    const resyncCall = mockTCalls.find(([key]) => key === 'media_server.resync_tooltip');
    expect(resyncCall?.[1]).toMatchObject({ server: 'Jellyfin' });

    const resyncButton = screen.getByRole('button', { name: 'media_server.resync_tooltip' });
    expect(resyncButton.className).toContain('btn-ghost');
    expect(resyncButton.className).toContain('btn-icon');
    expect(resyncButton.className).toContain('btn-md');
    expect(container.querySelector('.projects-detail-header-actions')?.contains(resyncButton)).toBe(
      true
    );

    await act(async () => {
      fireEvent.click(resyncButton);
      await Promise.resolve();
    });

    expect(mockResyncMediaServerSubtitles).toHaveBeenCalledTimes(1);
    const syncedButton = screen.getByRole('button', { name: 'emby.synced' });
    expect(syncedButton.className).toContain('btn-feedback-success');

    act(() => {
      vi.advanceTimersByTime(3000);
    });

    expect(screen.getByRole('button', { name: 'media_server.resync_tooltip' })).toBeDefined();
  });

  it('keeps legacy empty-icon media server records unchanged and passes resetIconValue to RenameModal when customized', async () => {
    useEmbyHistoryStore.getState().setContext('media-hist-2', {
      serverId: 'srv-emby',
      serverType: 'emby',
      serverUrl: 'http://localhost:8096',
      itemId: 'item-2',
      itemName: 'Movie Name',
      audioStreamIndex: 0,
      subtitleMode: 'bilingual',
      targetLanguage: 'zh-CN',
      overwriteExistingExternal: true,
    });
    mockHistoryItems.current = [
      {
        id: 'media-hist-2',
        type: 'batch',
        status: 'complete',
      },
    ];
    useTranscriptStore.setState({
      sourceHistoryId: 'media-hist-2',
      title: 'Movie Name',
      icon: null,
    });

    const { rerender } = render(<TranscriptWorkbench onClose={vi.fn()} />);

    expect(screen.getByTestId('icon-file-text')).toBeDefined();
    expect(screen.queryByTestId('media-server-header-icon')).toBeNull();

    await act(async () => {
      useTranscriptStore.setState({ icon: '🎬' });
    });
    rerender(<TranscriptWorkbench onClose={vi.fn()} />);

    expect(screen.getByText('🎬')).toBeDefined();
    expect(screen.queryByTestId('media-server-header-icon')).toBeNull();
    expect(screen.getByRole('button', { name: 'media_server.resync_tooltip' })).toBeDefined();

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'common.rename' }));
    });
    expect(screen.getByText('RenameModal').getAttribute('data-reset-icon')).toBe('system:emby');
  });

  it('persists icon: null when clearing a customized icon on rename', async () => {
    useTranscriptStore.setState({
      sourceHistoryId: 'hist-clear-icon',
      title: 'Meeting Notes',
      icon: '🎬',
    });

    render(<TranscriptWorkbench onClose={vi.fn()} />);

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'common.rename' }));
    });
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'ClearIconAndSave' }));
    });

    expect(mockUpdateItemMeta).toHaveBeenCalledWith('hist-clear-icon', {
      title: 'Meeting Notes',
      icon: null,
    });
    expect(useTranscriptStore.getState().sessions.default.icon).toBeNull();
  });

  it('passes the current history item projectId to generateAiTitle (and null for Inbox)', async () => {
    const mockedGenerateAiTitle = vi.mocked(generateAiTitle);
    mockedGenerateAiTitle.mockClear();

    const segments = [{ id: 'seg-1', text: 'Hello world', start: 0, end: 1, isFinal: true }];
    mockHistoryItems.current = [
      { id: 'hist-proj', projectId: 'proj-123', title: 'Project Item' },
      { id: 'hist-inbox', projectId: null, title: 'Inbox Item' },
    ];
    useTranscriptStore.setState({
      sourceHistoryId: 'hist-proj',
      title: 'Project Item',
      segments,
    });

    const { rerender } = render(<TranscriptWorkbench onClose={vi.fn()} />);

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'common.rename' }));
    });
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'GenerateAiTitle' }));
    });
    expect(mockedGenerateAiTitle).toHaveBeenLastCalledWith(segments, 'proj-123');

    useTranscriptStore.setState({ sourceHistoryId: 'hist-inbox', title: 'Inbox Item' });
    rerender(<TranscriptWorkbench onClose={vi.fn()} />);
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'GenerateAiTitle' }));
    });
    expect(mockedGenerateAiTitle).toHaveBeenLastCalledWith(segments, null);

    useTranscriptStore.setState({ sourceHistoryId: 'current', title: 'Live Session' });
    rerender(<TranscriptWorkbench onClose={vi.fn()} />);
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'GenerateAiTitle' }));
    });
    expect(mockedGenerateAiTitle).toHaveBeenLastCalledWith(segments, null);

    useTranscriptStore.setState({ sourceHistoryId: 'missing-id', title: 'Missing Item' });
    rerender(<TranscriptWorkbench onClose={vi.fn()} />);
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'GenerateAiTitle' }));
    });
    expect(mockedGenerateAiTitle).toHaveBeenLastCalledWith(segments, null);
  });
});
