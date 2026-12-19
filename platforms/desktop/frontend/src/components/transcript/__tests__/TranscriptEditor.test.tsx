import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { DEFAULT_CONFIG } from '../../../stores/configStore';
import { useSearchStore } from '../../../stores/searchStore';
import { useTranscriptEditHistoryStore } from '../../../stores/transcriptEditHistoryStore';
import { getPendingEditorCaret } from '../../../stores/transcriptRuntimeStore';
import { useTranscriptStore } from '../../../test-utils/transcriptStoreTestUtils';
import TranscriptEditor from '../TranscriptEditor';

// Mock scrollTo
window.HTMLElement.prototype.scrollIntoView = vi.fn();

// Mock Virtuoso
const { mockScrollToIndex, segmentRenderCounts, lastVirtuosoProps } = vi.hoisted(() => ({
  mockScrollToIndex: vi.fn(),
  segmentRenderCounts: new Map<string, number>(),
  lastVirtuosoProps: { current: null as any },
}));

vi.mock('react-virtuoso', async () => {
  const React = await import('react');
  return {
    Virtuoso: React.forwardRef((props: any, ref: any) => {
      lastVirtuosoProps.current = props;
      React.useImperativeHandle(ref, () => ({
        scrollToIndex: mockScrollToIndex,
      }));
      const Header = props.components?.Header;
      const Footer = props.components?.Footer;
      return (
        <div data-testid="virtuoso-list">
          {Header && (
            <div data-testid="virtuoso-header">
              <Header />
            </div>
          )}
          {props.data?.map((item: any, index: number) =>
            props.itemContent(index, item, props.context)
          )}
          {Footer && (
            <div data-testid="virtuoso-footer">
              <Footer />
            </div>
          )}
        </div>
      );
    }),
  };
});

// Mock i18n
const t = vi.fn((key: string, _options?: Record<string, unknown>) => key);
vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t,
  }),
  initReactI18next: {
    type: '3rdParty',
    init: () => undefined,
  },
}));

// Mock dialog
vi.mock('@tauri-apps/plugin-dialog', () => ({
  ask: vi.fn(),
}));

// Mock SegmentItem for per-segment render tracking
vi.mock('../SegmentItem', async () => {
  const React = await import('react');
  const mockFn = vi.fn((props: { segment: { id: string } }) => {
    segmentRenderCounts.set(props.segment.id, (segmentRenderCounts.get(props.segment.id) ?? 0) + 1);
    return <div>Segment</div>;
  });
  const Memoized = React.memo(mockFn);
  return {
    SegmentItem: Memoized,
  };
});

describe('TranscriptEditor', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useTranscriptEditHistoryStore.setState({ stacks: {}, toast: null });
    act(() => {
      useTranscriptStore.setState({
        segments: [],
        activeSegmentId: null,
        activeSegmentIndex: -1,
        isPlaying: false,
        editingSegmentId: null,
        config: DEFAULT_CONFIG,
        summaryStates: {},
        sourceHistoryId: null,
      });
    });
  });

  it('scrolls to active segment during playback', async () => {
    const segments = [
      { id: '1', start: 0, end: 1, text: 'One', isFinal: true, tokens: [], timestamps: [] },
      { id: '2', start: 1, end: 2, text: 'Two', isFinal: true, tokens: [], timestamps: [] },
      { id: '3', start: 2, end: 3, text: 'Three', isFinal: true, tokens: [], timestamps: [] },
    ];

    // Set initial state
    act(() => {
      useTranscriptStore.setState({
        segments,
        activeSegmentId: '1',
        activeSegmentIndex: 0,
        isPlaying: false,
      });
    });

    render(<TranscriptEditor />);

    // Start playing
    act(() => {
      useTranscriptStore.setState({ isPlaying: true });
    });

    // Changing active segment should trigger scroll
    act(() => {
      useTranscriptStore.setState({ activeSegmentId: '2', activeSegmentIndex: 1 });
    });

    expect(mockScrollToIndex).toHaveBeenCalledWith(
      expect.objectContaining({
        index: 1,
        align: 'center',
        behavior: 'smooth',
      })
    );
  });

  it('does not scroll if not playing', async () => {
    const segments = [
      { id: '1', start: 0, end: 1, text: 'One', isFinal: true, tokens: [], timestamps: [] },
      { id: '2', start: 1, end: 2, text: 'Two', isFinal: true, tokens: [], timestamps: [] },
    ];

    act(() => {
      useTranscriptStore.setState({
        segments,
        activeSegmentId: '1',
        isPlaying: false,
      });
    });

    render(<TranscriptEditor />);

    // Change active segment without playing
    act(() => {
      useTranscriptStore.setState({ activeSegmentId: '2' });
    });

    expect(mockScrollToIndex).not.toHaveBeenCalled();
  });

  it('renders only changed segments when context is stable (performance)', async () => {
    const segments = [
      { id: '1', start: 0, end: 1, text: 'One', isFinal: true, tokens: [], timestamps: [] },
      { id: '2', start: 1, end: 2, text: 'Two', isFinal: true, tokens: [], timestamps: [] },
      { id: '3', start: 2, end: 3, text: 'Three', isFinal: true, tokens: [], timestamps: [] },
    ];

    // Initial render
    act(() => {
      useTranscriptStore.setState({ segments });
    });

    segmentRenderCounts.clear();
    render(<TranscriptEditor />);

    // Initial mount renders each segment exactly once.
    expect(segmentRenderCounts.get('1')).toBe(1);
    expect(segmentRenderCounts.get('2')).toBe(1);
    expect(segmentRenderCounts.get('3')).toBe(1);

    // Update text of first segment
    act(() => {
      useTranscriptStore.getState().updateSegment('1', { text: 'One Updated' });
    });

    // With optimization, context is stable:
    // segment 1 re-renders exactly once, siblings stay memoized.
    expect(segmentRenderCounts.get('1')).toBe(2);
    expect(segmentRenderCounts.get('2')).toBe(1);
    expect(segmentRenderCounts.get('3')).toBe(1);
  });

  it('renders standard empty state when segments are empty regardless of recording', () => {
    act(() => {
      useTranscriptStore.setState({ segments: [], isRecording: true, isPaused: false });
    });

    const { container } = render(<TranscriptEditor />);
    expect(container.querySelector('.empty-state')).toBeTruthy();
    expect(container.querySelector('.transcript-ghost-segment')).toBeNull();
  });

  it('scrolls to end when recording receives new segments and shows resume button when detached', () => {
    const segments = [
      { id: '1', start: 0, end: 1, text: 'Hello', isFinal: true, tokens: [], timestamps: [] },
    ];

    act(() => {
      useTranscriptStore.setState({ segments, isRecording: true, isPaused: false });
    });

    const { container } = render(<TranscriptEditor />);

    // When a second segment arrives during recording, auto-scrolls to bottom
    act(() => {
      useTranscriptStore.setState({
        segments: [
          ...segments,
          { id: '2', start: 1, end: 2, text: 'World', isFinal: false, tokens: [], timestamps: [] },
        ],
      });
    });

    expect(mockScrollToIndex).toHaveBeenCalledWith(
      expect.objectContaining({
        index: 1,
        align: 'end',
      })
    );

    // User scrolls up (virtuoso signals atBottom = false)
    act(() => {
      lastVirtuosoProps.current.atBottomStateChange(false);
    });

    // Resume button appears
    const resumeBtn = container.querySelector('[data-testid="scroll-follow-resume-btn"]');
    expect(resumeBtn).toBeTruthy();

    mockScrollToIndex.mockClear();

    // Clicking resume scrolls to bottom
    act(() => {
      resumeBtn?.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    });

    expect(mockScrollToIndex).toHaveBeenCalledWith(
      expect.objectContaining({
        index: 1,
        align: 'end',
        behavior: 'smooth',
      })
    );
  });

  it('triggers search on Ctrl+F / Cmd+F when focused within .panel-right or .projects-detail-pane', () => {
    useSearchStore.setState({ isOpen: false });
    useTranscriptStore.setState({
      segments: [{ id: '1', start: 0, end: 1, text: 'Hello', isFinal: true }],
    });
    const wrapper = document.createElement('div');
    wrapper.className = 'panel-right';
    document.body.appendChild(wrapper);

    const { container } = render(<TranscriptEditor />, { container: wrapper });
    const editor = container.querySelector('.transcript-editor') as HTMLElement;
    expect(editor).toBeTruthy();

    // 1. Focused within .panel-right
    editor.focus();
    fireEvent.keyDown(window, { key: 'f', ctrlKey: true });
    expect(useSearchStore.getState().isOpen).toBe(true);

    useSearchStore.setState({ isOpen: false });

    // 2. Focused on body
    document.body.focus();
    fireEvent.keyDown(window, { key: 'f', metaKey: true });
    expect(useSearchStore.getState().isOpen).toBe(true);

    useSearchStore.setState({ isOpen: false });

    // 3. Focused outside both .panel-right and .projects-detail-pane
    const outsideInput = document.createElement('input');
    document.body.appendChild(outsideInput);
    outsideInput.focus();

    fireEvent.keyDown(window, { key: 'f', ctrlKey: true });
    expect(useSearchStore.getState().isOpen).toBe(false);

    document.body.removeChild(outsideInput);
    document.body.removeChild(wrapper);
  });

  it('ignores Ctrl+F and does not render SearchUI when isActive is false', () => {
    useSearchStore.setState({ isOpen: false });
    useTranscriptStore.setState({
      segments: [{ id: '1', start: 0, end: 1, text: 'Hello', isFinal: true }],
    });

    const { container } = render(<TranscriptEditor isActive={false} />);
    document.body.focus();
    fireEvent.keyDown(window, { key: 'f', ctrlKey: true });
    expect(useSearchStore.getState().isOpen).toBe(false);

    act(() => {
      useSearchStore.setState({ isOpen: true });
    });
    expect(container.querySelector('.search-ui-container')).toBeNull();
  });

  it('closes search when isActive transitions from true to false without affecting stays-inactive renders', () => {
    useSearchStore.setState({ isOpen: true });
    useTranscriptStore.setState({
      segments: [{ id: '1', start: 0, end: 1, text: 'Hello', isFinal: true }],
    });

    const { rerender } = render(<TranscriptEditor isActive={true} />);
    expect(useSearchStore.getState().isOpen).toBe(true);

    rerender(<TranscriptEditor isActive={false} />);
    expect(useSearchStore.getState().isOpen).toBe(false);

    // An always-inactive editor re-rendering should not close search opened by the active editor
    act(() => {
      useSearchStore.setState({ isOpen: true });
    });
    rerender(<TranscriptEditor isActive={false} />);
    expect(useSearchStore.getState().isOpen).toBe(true);
  });

  it('opens search with replace expanded on Ctrl+H and supports instant delete undo via toast and Ctrl+Z', () => {
    useSearchStore.setState({ isOpen: false, isReplaceOpen: false });
    useTranscriptStore.setState({
      segments: [
        {
          id: '1',
          start: 0,
          end: 1,
          text: '<p><span class="editor-bold"><strong>Hello</strong></span> world</p>',
          isFinal: true,
        },
        {
          id: '2',
          start: 1,
          end: 2,
          text: 'Second segment',
          isFinal: true,
        },
      ],
    });

    const wrapper = document.createElement('div');
    wrapper.className = 'panel-right';
    document.body.appendChild(wrapper);

    render(<TranscriptEditor />, { container: wrapper });

    // Word count strips HTML markup (Hello, world, Second, segment => 4)
    expect(t).toHaveBeenCalledWith('editor.word_count', expect.objectContaining({ count: 4 }));

    // Ctrl+H opens search with replace expanded
    fireEvent.keyDown(window, { key: 'h', ctrlKey: true });
    expect(useSearchStore.getState().isOpen).toBe(true);
    expect(useSearchStore.getState().isReplaceOpen).toBe(true);

    // Delete first segment without confirm modal and undo via toast
    act(() => {
      lastVirtuosoProps.current.context.onDelete('1');
    });
    expect(useTranscriptStore.getState().segments).toHaveLength(1);
    const toast = screen.getByRole('status');
    expect(toast.textContent).toContain('editor.deleted_segment');

    fireEvent.click(screen.getByRole('button', { name: 'editor.undo' }));
    expect(useTranscriptStore.getState().segments).toHaveLength(2);

    // Redo via Ctrl+Shift+Z, then Undo via Ctrl+Z
    fireEvent.keyDown(window, { key: 'z', ctrlKey: true, shiftKey: true });
    expect(useTranscriptStore.getState().segments).toHaveLength(1);

    fireEvent.keyDown(window, { key: 'z', ctrlKey: true });
    expect(useTranscriptStore.getState().segments).toHaveLength(2);

    document.body.removeChild(wrapper);
  });

  it('skips updateSegment on cancel or unchanged save, and navigates on save-and-navigate', () => {
    const originalSegments = [
      { id: '1', start: 0, end: 1, text: 'Hello <b>world</b>', isFinal: true },
      { id: '2', start: 1, end: 2, text: 'Next segment', isFinal: true },
    ];
    useTranscriptStore.setState({ segments: originalSegments, editingSegmentId: '1' });

    render(<TranscriptEditor />);
    const refAfterMount = useTranscriptStore.getState().segments;

    // Cancel leaves segments untouched
    act(() => {
      lastVirtuosoProps.current.context.onCancel('1');
    });
    expect(useTranscriptStore.getState().editingSegmentId).toBeNull();
    expect(useTranscriptStore.getState().segments).toBe(refAfterMount);

    // Saving equivalent Lexical HTML leaves segments untouched
    act(() => {
      lastVirtuosoProps.current.context.onSave(
        '1',
        '<p><span style="white-space: pre-wrap;">Hello </span><strong>world</strong></p>'
      );
    });
    expect(useTranscriptStore.getState().segments).toBe(refAfterMount);

    // Save and navigate moves editing focus to segment 2
    act(() => {
      lastVirtuosoProps.current.context.onSaveAndNavigate('1', '<p>Updated text</p>', 'next');
    });
    expect(useTranscriptStore.getState().segments[0].text).toBe('<p>Updated text</p>');
    expect(useTranscriptStore.getState().editingSegmentId).toBe('2');
  });

  it('merges current edited segment into previous segment on merge-with-prev and places caret at join', () => {
    useTranscriptStore.setState({
      segments: [
        { id: '1', start: 0, end: 1, text: '<p>Hello</p>', isFinal: true },
        { id: '2', start: 1, end: 2, text: '<p>world</p>', isFinal: true },
      ],
      editingSegmentId: '2',
    });

    render(<TranscriptEditor />);

    act(() => {
      lastVirtuosoProps.current.context.onMergeWithPrev('2', '<p>everyone</p>');
    });

    const state = useTranscriptStore.getState();
    expect(state.segments).toHaveLength(1);
    expect(state.segments[0].id).toBe('1');
    expect(state.segments[0].text).toContain('Hello');
    expect(state.segments[0].text).toContain('everyone');
    expect(state.editingSegmentId).toBe('1');
    // 'Hello' (5) + ' ' (1) => caret offset 6
    expect(getPendingEditorCaret('1')).toBe(6);

    // Undo via toast restores both original segments
    const toast = screen.getByRole('status');
    fireEvent.click(within(toast).getByRole('button', { name: 'editor.undo' }));
    expect(useTranscriptStore.getState().segments).toHaveLength(2);
    expect(useTranscriptStore.getState().segments[1].text).toBe('<p>world</p>');
  });
});
