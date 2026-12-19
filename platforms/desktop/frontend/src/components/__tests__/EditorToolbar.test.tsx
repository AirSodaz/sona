import { act, fireEvent, render, screen } from '@testing-library/react';
import {
  CAN_REDO_COMMAND,
  CAN_UNDO_COMMAND,
  FORMAT_TEXT_COMMAND,
  REDO_COMMAND,
  UNDO_COMMAND,
} from 'lexical';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  resetTranscriptStores,
  useTranscriptStore,
} from '../../test-utils/transcriptStoreTestUtils';
import { EditorToolbar } from '../EditorToolbar';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (_key: string, fallbackOrOptions?: string | { defaultValue?: string }) => {
      if (typeof fallbackOrOptions === 'string') {
        return fallbackOrOptions;
      }

      return fallbackOrOptions?.defaultValue || _key;
    },
  }),
}));

vi.mock('../../stores/transcriptRuntimeStore', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../stores/transcriptRuntimeStore')>();
  return {
    ...actual,
    getActiveEditor: vi.fn(),
    getActiveEditorForOwner: vi.fn(),
  };
});

import { getActiveEditor, getActiveEditorForOwner } from '../../stores/transcriptRuntimeStore';

describe('EditorToolbar', () => {
  let dispatchMock: ReturnType<typeof vi.fn>;
  let updateMock: ReturnType<typeof vi.fn>;
  const flushMicrotasks = async () => {
    await act(async () => {
      await Promise.resolve();
    });
  };

  beforeEach(() => {
    vi.clearAllMocks();
    resetTranscriptStores();
    dispatchMock = vi.fn();
    updateMock = vi.fn();
    const mockEditor = {
      dispatchCommand: dispatchMock,
      update: updateMock,
    } as any;
    vi.mocked(getActiveEditor).mockReturnValue(mockEditor);
    vi.mocked(getActiveEditorForOwner).mockReturnValue(mockEditor);
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('does not render when there is no saved item and no active edit session', () => {
    const { container } = render(<EditorToolbar />);
    expect(container.firstChild).toBeNull();
  });

  it('does not synthesize a saved status for an opened history item without an auto-save record', () => {
    useTranscriptStore.setState({ sourceHistoryId: 'hist-1' });

    const { container } = render(<EditorToolbar />);

    expect(container.firstChild).toBeNull();
    expect(screen.queryByRole('status')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Undo' })).toBeNull();
  });

  it('does not render stale auto-save status when opening a persisted transcript', () => {
    useTranscriptStore.setState({
      autoSaveStates: {
        'hist-1': {
          status: 'saving',
          updatedAt: Date.now(),
        },
      },
    });

    useTranscriptStore
      .getState()
      .loadTranscript(
        [{ id: 'seg-1', text: 'Loaded text', start: 0, end: 1, isFinal: true }],
        'hist-1'
      );

    const { container } = render(<EditorToolbar />);

    expect(container.firstChild).toBeNull();
    expect(screen.queryByRole('status')).toBeNull();
  });

  it('does not show a save pill for unsaved content while still exposing edit controls', () => {
    useTranscriptStore.setState({ editingSegmentId: 'seg-1' });

    render(<EditorToolbar />);

    expect(screen.queryByRole('status')).toBeNull();
    screen.getByRole('button', { name: 'Undo' });
  });

  it('shows a lightweight saving status while auto-save is running', () => {
    useTranscriptStore.setState({
      sourceHistoryId: 'hist-1',
      autoSaveStates: {
        'hist-1': {
          status: 'saving',
          updatedAt: Date.now(),
        },
      },
    });

    render(<EditorToolbar />);

    expect(screen.getByRole('status').textContent).toContain('Saving...');
    expect(screen.queryByRole('button', { name: 'Undo' })).toBeNull();
  });

  it('hides the saved status after 1.5 seconds', async () => {
    vi.useFakeTimers();
    useTranscriptStore.setState({
      sourceHistoryId: 'hist-1',
      autoSaveStates: {
        'hist-1': {
          status: 'saved',
          updatedAt: Date.now(),
        },
      },
    });

    render(<EditorToolbar />);
    await flushMicrotasks();

    expect(screen.getByRole('status').textContent).toContain('Saved');

    await act(async () => {
      await vi.advanceTimersByTimeAsync(1500);
    });

    expect(screen.queryByRole('status')).toBeNull();
  });

  it('renders editor controls while editing and reflects auto-save errors', () => {
    useTranscriptStore.setState({
      editingSegmentId: 'seg-1',
      sourceHistoryId: 'hist-1',
      autoSaveStates: {
        'hist-1': {
          status: 'error',
          updatedAt: Date.now(),
        },
      },
    });

    render(<EditorToolbar />);

    expect(screen.getByRole('status').textContent).toContain('Save failed');
    screen.getByRole('button', { name: 'Undo' });
    screen.getByRole('button', { name: 'Bold' });
  });

  it('renders failure message in a tooltip when auto-save fails', () => {
    useTranscriptStore.setState({
      sourceHistoryId: 'hist-1',
      autoSaveStates: {
        'hist-1': {
          status: 'error',
          updatedAt: Date.now(),
          errorMessage: 'Disk is full: cannot write to SQLite database',
        },
      },
    });

    render(<EditorToolbar />);

    const statusEl = screen.getByRole('status');
    expect(statusEl.textContent).toContain('Save failed');
    const tooltipEl = screen.getByRole('tooltip');
    expect(tooltipEl.textContent).toContain('Disk is full: cannot write to SQLite database');
  });

  it('dispatches lexical commands on button click', () => {
    useTranscriptStore.setState({ editingSegmentId: 'seg-1' });

    render(<EditorToolbar />);

    fireEvent.click(screen.getByRole('button', { name: 'Bold' }));
    expect(dispatchMock).toHaveBeenCalledWith(FORMAT_TEXT_COMMAND, 'bold');

    fireEvent.click(screen.getByRole('button', { name: 'Italic' }));
    expect(dispatchMock).toHaveBeenCalledWith(FORMAT_TEXT_COMMAND, 'italic');

    fireEvent.click(screen.getByRole('button', { name: 'Underline' }));
    expect(dispatchMock).toHaveBeenCalledWith(FORMAT_TEXT_COMMAND, 'underline');

    fireEvent.click(screen.getByRole('button', { name: 'Strikethrough' }));
    expect(dispatchMock).toHaveBeenCalledWith(FORMAT_TEXT_COMMAND, 'strikethrough');

    fireEvent.click(screen.getByRole('button', { name: 'Code' }));
    expect(dispatchMock).toHaveBeenCalledWith(FORMAT_TEXT_COMMAND, 'code');

    fireEvent.click(screen.getByRole('button', { name: 'Undo' }));
    expect(dispatchMock).toHaveBeenCalledWith(UNDO_COMMAND, undefined);

    fireEvent.click(screen.getByRole('button', { name: 'Redo' }));
    expect(dispatchMock).toHaveBeenCalledWith(REDO_COMMAND, undefined);

    fireEvent.click(screen.getByRole('button', { name: 'Split segment' }));
    expect(updateMock).toHaveBeenCalled();
  });

  it('prevents default on mouse down to preserve focus', () => {
    useTranscriptStore.setState({ editingSegmentId: 'seg-1' });

    render(<EditorToolbar />);

    const boldButton = screen.getByRole('button', { name: 'Bold' });
    const event = new MouseEvent('mousedown', {
      bubbles: true,
      cancelable: true,
    });
    const preventDefaultSpy = vi.spyOn(event, 'preventDefault');

    fireEvent(boldButton, event);

    expect(preventDefaultSpy).toHaveBeenCalled();
  });

  it('tracks Undo/Redo disabled states from reactive lexical commands', () => {
    const commandHandlers = new Map<unknown, (payload: any) => boolean>();
    const unregister = vi.fn();
    const reactiveEditor = {
      dispatchCommand: dispatchMock,
      update: updateMock,
      getEditorState: () => ({ read: () => undefined }),
      registerUpdateListener: () => unregister,
      registerCommand: (command: unknown, handler: (payload: any) => boolean) => {
        commandHandlers.set(command, handler);
        return unregister;
      },
    } as any;
    vi.mocked(getActiveEditor).mockReturnValue(reactiveEditor);
    vi.mocked(getActiveEditorForOwner).mockReturnValue(reactiveEditor);

    useTranscriptStore.setState({ editingSegmentId: 'seg-1' });
    render(<EditorToolbar />);

    const undoButton = screen.getByRole('button', { name: 'Undo' }) as HTMLButtonElement;
    const redoButton = screen.getByRole('button', { name: 'Redo' }) as HTMLButtonElement;
    expect(undoButton.disabled).toBe(true);
    expect(redoButton.disabled).toBe(true);

    act(() => {
      commandHandlers.get(CAN_UNDO_COMMAND)?.(true);
      commandHandlers.get(CAN_REDO_COMMAND)?.(true);
    });
    expect((screen.getByRole('button', { name: 'Undo' }) as HTMLButtonElement).disabled).toBe(
      false
    );
    expect((screen.getByRole('button', { name: 'Redo' }) as HTMLButtonElement).disabled).toBe(
      false
    );
  });

  it('ignores an active editor owned by a different session', () => {
    const registerUpdateListener = vi.fn(() => vi.fn());
    vi.mocked(getActiveEditor).mockReturnValue({
      dispatchCommand: dispatchMock,
      update: updateMock,
      registerUpdateListener,
    } as any);
    vi.mocked(getActiveEditorForOwner).mockReturnValue(null);

    useTranscriptStore.setState({ editingSegmentId: 'seg-1' });
    render(<EditorToolbar />);

    expect(registerUpdateListener).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Bold' }));
    expect(dispatchMock).not.toHaveBeenCalled();
  });
});
