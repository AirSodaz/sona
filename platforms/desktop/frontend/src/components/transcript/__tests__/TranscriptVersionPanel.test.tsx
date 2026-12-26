import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { transcriptSnapshotService } from '../../../services/transcriptSnapshotService';
import { useHistoryStore } from '../../../stores/historyStore';
import {
  resetTranscriptStores,
  useTranscriptStore,
} from '../../../test-utils/transcriptStoreTestUtils';
import { TranscriptVersionPanel } from '../TranscriptVersionPanel';

const confirmMock = vi.fn();
const showErrorMock = vi.fn();
const tMock = vi.fn((key: string, options?: Record<string, unknown>) =>
  typeof options?.count === 'number' ? `${key}:${options.count}` : key
);

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: tMock,
  }),
}));

vi.mock('../../../services/transcriptSnapshotService', () => ({
  transcriptSnapshotService: {
    buildDiff: vi.fn(),
    createSnapshot: vi.fn(),
    createManualCheckpoint: vi.fn(),
    updateSnapshotMeta: vi.fn(),
    deleteSnapshot: vi.fn(),
    listSnapshots: vi.fn(),
    loadSnapshot: vi.fn(),
    restoreDiffRows: vi.fn(),
  },
}));

vi.mock('../../../stores/dialogStore', () => ({
  useDialogStore: (
    selector: (state: { confirm: typeof confirmMock; showError: typeof showErrorMock }) => unknown
  ) =>
    selector({
      confirm: confirmMock,
      showError: showErrorMock,
    }),
}));

describe('TranscriptVersionPanel', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    resetTranscriptStores();
    confirmMock.mockResolvedValue(true);
    vi.mocked(transcriptSnapshotService.createSnapshot).mockResolvedValue(null);
    vi.mocked(transcriptSnapshotService.createManualCheckpoint).mockResolvedValue(null);
    vi.mocked(transcriptSnapshotService.updateSnapshotMeta).mockResolvedValue(null);
    vi.mocked(transcriptSnapshotService.deleteSnapshot).mockResolvedValue(undefined);
    vi.mocked(transcriptSnapshotService.buildDiff).mockResolvedValue({
      rows: [],
      changedCount: 0,
      addedCount: 0,
      removedCount: 0,
      modifiedCount: 0,
    });
    vi.mocked(transcriptSnapshotService.restoreDiffRows).mockResolvedValue([]);
    useHistoryStore.setState({
      commitSystemTranscriptUpdate: vi.fn().mockResolvedValue(undefined),
      commitTranscriptEdit: vi.fn().mockResolvedValue({
        status: 'committed',
        item: { id: 'history-a' },
        snapshot: {
          id: 'restore-snap',
          historyId: 'history-a',
          reason: 'restore',
          createdAt: 2,
          segmentCount: 1,
          pinned: false,
        },
      }),
      updateTranscript: vi.fn().mockResolvedValue(undefined),
    } as Partial<ReturnType<typeof useHistoryStore.getState>>);
  });

  it('renders an empty snapshot state', async () => {
    vi.mocked(transcriptSnapshotService.listSnapshots).mockResolvedValue([]);

    render(<TranscriptVersionPanel isOpen historyId="history-a" onClose={vi.fn()} />);

    await waitFor(() => {
      screen.getByText('versions.empty');
    });

    expect(
      screen.getByRole('button', { name: 'versions.restore_selected' }).classList.contains('btn-md')
    ).toBe(true);
    expect(
      screen.getByRole('button', { name: 'versions.restore_all' }).classList.contains('btn-md')
    ).toBe(true);
    expect(screen.getByRole('button', { name: 'common.close' }).classList.contains('btn-md')).toBe(
      true
    );
  });

  it('restores selected diff rows atomically via commitTranscriptEdit with restore reason', async () => {
    const commitTranscriptEdit = vi.fn().mockResolvedValue({
      status: 'committed',
      item: { id: 'history-a' },
      snapshot: {
        id: 'restore-snap',
        historyId: 'history-a',
        reason: 'restore',
        createdAt: 2,
        segmentCount: 1,
        pinned: false,
      },
    });
    const currentSegment = { id: 'seg-1', start: 0, end: 1, text: 'new', isFinal: true };
    const snapshotSegment = { id: 'seg-1', start: 0, end: 1, text: 'old', isFinal: true };
    useHistoryStore.setState({ commitTranscriptEdit } as Partial<
      ReturnType<typeof useHistoryStore.getState>
    >);
    useTranscriptStore.setState({
      sourceHistoryId: 'history-a',
      segments: [currentSegment],
    });
    vi.mocked(transcriptSnapshotService.listSnapshots).mockResolvedValue([
      {
        id: 'snapshot-1',
        historyId: 'history-a',
        reason: 'polish',
        createdAt: 1,
        segmentCount: 1,
        pinned: false,
      },
    ]);
    vi.mocked(transcriptSnapshotService.loadSnapshot).mockResolvedValue({
      metadata: {
        id: 'snapshot-1',
        historyId: 'history-a',
        reason: 'polish',
        createdAt: 1,
        segmentCount: 1,
        pinned: false,
      },
      segments: [snapshotSegment],
    });
    vi.mocked(transcriptSnapshotService.buildDiff).mockResolvedValue({
      changedCount: 1,
      addedCount: 0,
      removedCount: 0,
      modifiedCount: 1,
      rows: [
        {
          id: 'diff-0-0',
          status: 'modified',
          snapshotSegment,
          currentSegment,
          snapshotIndex: 0,
          currentIndex: 0,
          changedFields: ['text'],
          textDiff: [
            { kind: 'removed', text: 'old' },
            { kind: 'added', text: 'new' },
          ],
        },
      ],
    });
    vi.mocked(transcriptSnapshotService.restoreDiffRows).mockResolvedValue([snapshotSegment]);

    render(<TranscriptVersionPanel isOpen historyId="history-a" onClose={vi.fn()} />);

    await waitFor(() => {
      screen.getByText('old');
    });

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'versions.diff.modified' }));
    });
    await act(async () => {
      fireEvent.click(screen.getByText('versions.restore_selected'));
    });

    expect(transcriptSnapshotService.restoreDiffRows).toHaveBeenCalledWith(
      [expect.objectContaining({ id: 'diff-0-0', status: 'modified' })],
      expect.any(Set)
    );
    expect(commitTranscriptEdit).toHaveBeenCalledWith(
      'history-a',
      expect.any(String),
      [expect.objectContaining({ text: 'new' })],
      [expect.objectContaining({ text: 'old' })],
      'restore'
    );
  });

  it('supports creating a manual checkpoint, pinning, and deleting snapshots', async () => {
    const seg = { id: 'seg-1', start: 0, end: 1, text: 'hello', isFinal: true };
    useTranscriptStore.setState({
      sourceHistoryId: 'history-a',
      segments: [seg],
    });
    const initialSnapshot = {
      id: 'snapshot-1',
      historyId: 'history-a',
      reason: 'polish' as const,
      createdAt: 100,
      segmentCount: 1,
      pinned: false,
    };
    vi.mocked(transcriptSnapshotService.listSnapshots).mockResolvedValue([initialSnapshot]);
    vi.mocked(transcriptSnapshotService.loadSnapshot).mockResolvedValue({
      metadata: initialSnapshot,
      segments: [seg],
    });
    vi.mocked(transcriptSnapshotService.createManualCheckpoint).mockResolvedValue({
      id: 'checkpoint-1',
      historyId: 'history-a',
      reason: 'manual_checkpoint',
      createdAt: 200,
      segmentCount: 1,
      label: 'Client approved',
      pinned: false,
    });

    render(<TranscriptVersionPanel isOpen historyId="history-a" onClose={vi.fn()} />);

    await waitFor(() => {
      screen.getByText('versions.reason.polish');
    });

    // Save manual checkpoint with custom label.
    fireEvent.click(screen.getByRole('button', { name: 'versions.create_checkpoint' }));
    fireEvent.change(screen.getByPlaceholderText('versions.checkpoint_placeholder'), {
      target: { value: 'Client approved' },
    });
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'versions.save_checkpoint' }));
    });
    expect(transcriptSnapshotService.createManualCheckpoint).toHaveBeenCalledWith(
      'history-a',
      [expect.objectContaining({ text: 'hello' })],
      { label: 'Client approved', pinned: false }
    );

    // Pin snapshot.
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'versions.pin_snapshot' }));
    });
    expect(transcriptSnapshotService.updateSnapshotMeta).toHaveBeenCalledWith(
      'history-a',
      'snapshot-1',
      { pinned: true }
    );

    // Delete snapshot.
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'versions.delete_snapshot' }));
    });
    expect(transcriptSnapshotService.deleteSnapshot).toHaveBeenCalledWith(
      'history-a',
      'snapshot-1'
    );
  });

  it('protects initial snapshots from unpinning/deleting, displays current badge, and disables restore_all when unchanged', async () => {
    const seg = { id: 'seg-1', start: 0, end: 1, text: 'hello', isFinal: true };
    useTranscriptStore.setState({
      sourceHistoryId: 'history-a',
      segments: [seg],
    });
    const initialSnapshot = {
      id: 'initial-history-a',
      historyId: 'history-a',
      reason: 'initial' as const,
      createdAt: 100,
      segmentCount: 1,
      pinned: true,
      matchesCurrent: true,
    };
    vi.mocked(transcriptSnapshotService.listSnapshots).mockResolvedValue([initialSnapshot]);
    vi.mocked(transcriptSnapshotService.loadSnapshot).mockResolvedValue({
      metadata: initialSnapshot,
      segments: [seg],
    });
    vi.mocked(transcriptSnapshotService.buildDiff).mockResolvedValue({
      rows: [],
      changedCount: 0,
      addedCount: 0,
      removedCount: 0,
      modifiedCount: 0,
    });

    render(<TranscriptVersionPanel isOpen historyId="history-a" onClose={vi.fn()} />);

    await waitFor(() => {
      screen.getByText('versions.current_badge');
    });

    expect(screen.queryByRole('button', { name: 'versions.unpin_snapshot' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'versions.delete_snapshot' })).toBeNull();
    expect(screen.getByRole('button', { name: 'versions.edit_label' })).toBeTruthy();
    expect(
      (screen.getByRole('button', { name: 'versions.restore_all' }) as HTMLButtonElement).disabled
    ).toBe(true);
  });
});
