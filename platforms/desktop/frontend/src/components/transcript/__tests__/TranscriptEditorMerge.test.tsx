import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { $getRoot, $getSelection, $isRangeSelection, $isTextNode } from 'lexical';
import { StrictMode } from 'react';
import { VirtuosoMockContext } from 'react-virtuoso';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { TranscriptSessionProvider } from '../../../contexts/TranscriptSessionContext';
import { useSearchStore } from '../../../stores/searchStore';
import { useTranscriptEditHistoryStore } from '../../../stores/transcriptEditHistoryStore';
import { getActiveEditor } from '../../../stores/transcriptRuntimeStore';
import { useTranscriptStore } from '../../../stores/transcriptStore';
import { ContextMenuProvider } from '../../context-menu/ContextMenuProvider';
import { TranscriptEditor } from '../TranscriptEditor';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({ t: (key: string) => key }),
  initReactI18next: { type: '3rdParty', init: () => undefined },
}));

function renderRealVirtuosoEditor(sessionId = 'hist-merge') {
  return render(
    <StrictMode>
      <VirtuosoMockContext.Provider value={{ viewportHeight: 500, itemHeight: 50 }}>
        <ContextMenuProvider>
          <TranscriptSessionProvider sessionId={sessionId} isActive={true}>
            <TranscriptEditor isActive={true} />
          </TranscriptSessionProvider>
        </ContextMenuProvider>
      </VirtuosoMockContext.Provider>
    </StrictMode>
  );
}

describe('TranscriptEditor double-Backspace merge with real Virtuoso', () => {
  beforeEach(() => {
    Object.defineProperty(Range.prototype, 'getBoundingClientRect', {
      configurable: true,
      value: vi.fn(() => new DOMRect()),
    });
    useTranscriptEditHistoryStore.setState({ stacks: {} });
    useTranscriptStore.getState().openSession({
      segments: [
        {
          id: '1',
          start: 0,
          end: 2,
          text: '<p><span style="white-space: pre-wrap;">你好</span></p>',
          isFinal: true,
        },
        {
          id: '2',
          start: 2,
          end: 4,
          text: '<p><span style="white-space: pre-wrap;">世界</span></p>',
          isFinal: true,
        },
      ],
      sourceHistoryId: 'hist-merge',
    });
    useTranscriptStore.getState().setEditingSegmentIdForSession('hist-merge', '2');
  });

  it('keeps merged text in surviving editor DOM and store across Virtuoso layout sync and blur', async () => {
    const { container } = renderRealVirtuosoEditor();

    const editor = await waitFor(() => {
      const active = getActiveEditor();
      expect(active).not.toBeNull();
      return active!;
    });

    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(
          () => {
            const first = $getRoot().getFirstDescendant();
            if ($isTextNode(first)) {
              first.select(0, 0);
            }
          },
          { onUpdate: resolve }
        )
      );
    });

    const input = container.querySelector('[contenteditable="true"]') as HTMLElement;
    fireEvent.keyDown(input, { key: 'Backspace' });
    fireEvent.keyDown(input, { key: 'Backspace' });

    // Surviving SegmentEditor must immediately display the merged text, not stale pre-merge text.
    const survivingInput = container.querySelector('[contenteditable="true"]') as HTMLElement;
    expect(survivingInput.textContent).toBe('你好世界');

    const sessionBeforeBlur = useTranscriptStore.getState().sessions['hist-merge'];
    expect(sessionBeforeBlur.segments).toHaveLength(1);
    expect(sessionBeforeBlur.editingSegmentId).toBe('1');
    expect(sessionBeforeBlur.segments[0].text).toContain('你好');
    expect(sessionBeforeBlur.segments[0].text).toContain('世界');

    // Caret in the surviving Lexical editor is placed at the join boundary (offset 2).
    const survivingEditor = await waitFor(() => {
      const active = getActiveEditor();
      expect(active).not.toBeNull();
      return active!;
    });
    let caretOffset = -1;
    survivingEditor.read(() => {
      const selection = $getSelection();
      if ($isRangeSelection(selection) && selection.isCollapsed()) {
        const textNodes = $getRoot().getAllTextNodes();
        let offset = 0;
        for (const node of textNodes) {
          if (node.getKey() === selection.anchor.key) {
            caretOffset = offset + selection.anchor.offset;
            break;
          }
          offset += node.getTextContentSize();
        }
      }
    });
    expect(caretOffset).toBe(2);

    // Blurring the surviving editor commits the merged text instead of overwriting it with stale text.
    fireEvent.blur(survivingInput);

    const sessionAfterBlur = useTranscriptStore.getState().sessions['hist-merge'];
    expect(sessionAfterBlur.editingSegmentId).toBeNull();
    expect(sessionAfterBlur.segments).toHaveLength(1);
    expect(sessionAfterBlur.segments[0].text).toContain('你好');
    expect(sessionAfterBlur.segments[0].text).toContain('世界');
  });

  it('preserves dirty unsaved edits and ignores synthetic unmount blur on the removed segment', async () => {
    const { container } = renderRealVirtuosoEditor();

    const editor = await waitFor(() => getActiveEditor()!);
    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(
          () => {
            const first = $getRoot().getFirstDescendant();
            if ($isTextNode(first)) {
              first.setTextContent('新世界');
              first.select(0, 0);
            }
          },
          { onUpdate: resolve }
        )
      );
    });

    const oldInput = container.querySelector('[contenteditable="true"]') as HTMLElement;
    fireEvent.keyDown(oldInput, { key: 'Backspace' });
    fireEvent.keyDown(oldInput, { key: 'Backspace' });
    // Simulate WebView2 firing blur on the unmounting contentEditable after merge.
    fireEvent.blur(oldInput);

    const survivingInput = container.querySelector('[contenteditable="true"]') as HTMLElement;
    expect(survivingInput.textContent).toBe('你好新世界');

    const session = useTranscriptStore.getState().sessions['hist-merge'];
    expect(session.editingSegmentId).toBe('1');
    expect(session.segments).toHaveLength(1);
    expect(session.segments[0].text).toContain('你好');
    expect(session.segments[0].text).toContain('新世界');
  });

  it('merges cleanly back into one segment immediately after Enter split', async () => {
    useTranscriptStore.getState().setSegmentsForSession('hist-merge', [
      {
        id: '1',
        start: 0,
        end: 4,
        text: '<p><span style="white-space: pre-wrap;">你好世界</span></p>',
        isFinal: true,
      },
    ]);
    useTranscriptStore.getState().setEditingSegmentIdForSession('hist-merge', '1');

    const { container } = renderRealVirtuosoEditor();

    const editor = await waitFor(() => getActiveEditor()!);
    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(
          () => {
            const first = $getRoot().getFirstDescendant();
            if ($isTextNode(first)) {
              first.select(2, 2);
            }
          },
          { onUpdate: resolve }
        )
      );
    });

    const input1 = container.querySelector('[contenteditable="true"]') as HTMLElement;
    fireEvent.keyDown(input1, { key: 'Enter' });

    await waitFor(() => {
      const session = useTranscriptStore.getState().sessions['hist-merge'];
      expect(session.segments).toHaveLength(2);
      const editable = container.querySelector('[contenteditable="true"]');
      expect(editable?.textContent).toBe('世界');
    });

    // Newly split right segment already starts with caret at offset 0.
    const input2 = container.querySelector('[contenteditable="true"]') as HTMLElement;
    fireEvent.keyDown(input2, { key: 'Backspace' });
    fireEvent.keyDown(input2, { key: 'Backspace' });

    const mergedInput = container.querySelector('[contenteditable="true"]') as HTMLElement;
    expect(mergedInput.textContent).toBe('你好世界');

    fireEvent.blur(mergedInput);
    const afterBlur = useTranscriptStore.getState().sessions['hist-merge'];
    expect(afterBlur.segments).toHaveLength(1);
    expect(afterBlur.segments[0].text).toContain('你好');
    expect(afterBlur.segments[0].text).toContain('世界');
  });

  it('syncs editor content when surviving segment remains mounted (prev.start > current.start)', async () => {
    // Directly seed out-of-order timestamps in store state without sort normalization.
    useTranscriptStore.setState((state) => ({
      sessions: {
        ...state.sessions,
        'hist-merge': {
          ...state.sessions['hist-merge'],
          segments: [
            { id: '1', start: 5, end: 7, text: '<p>后段</p>', isFinal: true },
            { id: '2', start: 1, end: 3, text: '<p>先段</p>', isFinal: true },
          ],
          editingSegmentId: '2',
        },
      },
    }));

    const { container } = renderRealVirtuosoEditor();

    const editor = await waitFor(() => getActiveEditor()!);
    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(() => $getRoot().selectStart(), { onUpdate: resolve })
      );
    });

    const input = container.querySelector('[contenteditable="true"]') as HTMLElement;
    fireEvent.keyDown(input, { key: 'Backspace' });
    fireEvent.keyDown(input, { key: 'Backspace' });

    await waitFor(() => {
      const editable = container.querySelector('[contenteditable="true"]');
      expect(editable?.textContent).toBe('先段后段');
    });

    const editable = container.querySelector('[contenteditable="true"]') as HTMLElement;
    fireEvent.blur(editable);
    const session = useTranscriptStore.getState().sessions['hist-merge'];
    expect(session.segments).toHaveLength(1);
    expect(session.segments[0].id).toBe('2');
    expect(session.segments[0].text).toContain('先段');
    expect(session.segments[0].text).toContain('后段');
  });

  it('supports chaining double-Backspace merges across three segments without stale canMergeWithPrev', async () => {
    useTranscriptStore.getState().setSegmentsForSession('hist-merge', [
      { id: '1', start: 0, end: 2, text: '第一段', isFinal: true },
      { id: '2', start: 2, end: 4, text: '第二段', isFinal: true },
      { id: '3', start: 4, end: 6, text: '第三段', isFinal: true },
    ]);
    useTranscriptStore.getState().setEditingSegmentIdForSession('hist-merge', '3');

    const { container } = renderRealVirtuosoEditor();

    const editor3 = await waitFor(() => getActiveEditor()!);
    await act(async () => {
      await new Promise<void>((resolve) =>
        editor3.update(() => $getRoot().selectStart(), { onUpdate: resolve })
      );
    });

    const input3 = container.querySelector('[contenteditable="true"]') as HTMLElement;
    fireEvent.keyDown(input3, { key: 'Backspace' });
    fireEvent.keyDown(input3, { key: 'Backspace' });

    await waitFor(() => {
      expect(container.querySelector('[contenteditable="true"]')?.textContent).toBe('第二段第三段');
    });

    // Move caret to the start of segment 2 and merge into segment 1 as well.
    const editor2 = await waitFor(() => getActiveEditor()!);
    await act(async () => {
      await new Promise<void>((resolve) =>
        editor2.update(() => $getRoot().selectStart(), { onUpdate: resolve })
      );
    });

    const input2 = container.querySelector('[contenteditable="true"]') as HTMLElement;
    fireEvent.keyDown(input2, { key: 'Backspace' });
    fireEvent.keyDown(input2, { key: 'Backspace' });

    await waitFor(() => {
      expect(container.querySelector('[contenteditable="true"]')?.textContent).toBe(
        '第一段第二段第三段'
      );
    });

    const finalInput = container.querySelector('[contenteditable="true"]') as HTMLElement;
    fireEvent.blur(finalInput);

    const session = useTranscriptStore.getState().sessions['hist-merge'];
    expect(session.segments).toHaveLength(1);
    expect(session.segments[0].text).toContain('第一段');
    expect(session.segments[0].text).toContain('第二段');
    expect(session.segments[0].text).toContain('第三段');
  });

  it('supports Ctrl+Z undo and Ctrl+Shift+Z / Ctrl+Y redo directly inside focused SegmentEditor after double-Backspace merge', async () => {
    const { container } = renderRealVirtuosoEditor();

    const editor = await waitFor(() => getActiveEditor()!);
    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(() => $getRoot().selectStart(), { onUpdate: resolve })
      );
    });

    const input2 = container.querySelector('[contenteditable="true"]') as HTMLElement;
    fireEvent.keyDown(input2, { key: 'Backspace' });
    fireEvent.keyDown(input2, { key: 'Backspace' });

    const mergedInput = container.querySelector('[contenteditable="true"]') as HTMLElement;
    expect(mergedInput.textContent).toBe('你好世界');
    expect(useTranscriptStore.getState().sessions['hist-merge'].segments).toHaveLength(1);

    // Undo directly while focus remains inside the surviving SegmentEditor.
    fireEvent.keyDown(mergedInput, { key: 'z', ctrlKey: true });

    await waitFor(() => {
      const session = useTranscriptStore.getState().sessions['hist-merge'];
      expect(session.segments).toHaveLength(2);
      expect(session.editingSegmentId).toBe('2');
      expect(container.querySelector('[contenteditable="true"]')?.textContent).toBe('世界');
    });

    // Redo via Ctrl+Shift+Z directly inside SegmentEditor.
    const restoredInput = container.querySelector('[contenteditable="true"]') as HTMLElement;
    fireEvent.keyDown(restoredInput, { key: 'z', ctrlKey: true, shiftKey: true });

    await waitFor(() => {
      const session = useTranscriptStore.getState().sessions['hist-merge'];
      expect(session.segments).toHaveLength(1);
      expect(session.editingSegmentId).toBe('1');
      expect(container.querySelector('[contenteditable="true"]')?.textContent).toBe('你好世界');
    });

    // Undo again, then Redo via Ctrl+Y directly inside SegmentEditor.
    const redoneInput = container.querySelector('[contenteditable="true"]') as HTMLElement;
    fireEvent.keyDown(redoneInput, { key: 'z', ctrlKey: true });

    await waitFor(() => {
      expect(useTranscriptStore.getState().sessions['hist-merge'].segments).toHaveLength(2);
    });

    const restoredInputAgain = container.querySelector('[contenteditable="true"]') as HTMLElement;
    fireEvent.keyDown(restoredInputAgain, { key: 'y', ctrlKey: true });

    await waitFor(() => {
      const session = useTranscriptStore.getState().sessions['hist-merge'];
      expect(session.segments).toHaveLength(1);
      expect(container.querySelector('[contenteditable="true"]')?.textContent).toBe('你好世界');
    });
  });

  it('enables EditorToolbar Undo and Redo buttons for double-Backspace merge', async () => {
    const { container } = renderRealVirtuosoEditor();

    const editor = await waitFor(() => getActiveEditor()!);
    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(() => $getRoot().selectStart(), { onUpdate: resolve })
      );
    });

    const input2 = container.querySelector('[contenteditable="true"]') as HTMLElement;
    fireEvent.keyDown(input2, { key: 'Backspace' });
    fireEvent.keyDown(input2, { key: 'Backspace' });

    const undoButton = screen.getByRole('button', { name: 'editor.undo' }) as HTMLButtonElement;
    const redoButton = screen.getByRole('button', { name: 'editor.redo' }) as HTMLButtonElement;
    expect(undoButton.disabled).toBe(false);
    expect(redoButton.disabled).toBe(true);

    fireEvent.click(undoButton);

    await waitFor(() => {
      expect(useTranscriptStore.getState().sessions['hist-merge'].segments).toHaveLength(2);
      expect(
        (screen.getByRole('button', { name: 'editor.redo' }) as HTMLButtonElement).disabled
      ).toBe(false);
    });

    fireEvent.click(screen.getByRole('button', { name: 'editor.redo' }));

    await waitFor(() => {
      const session = useTranscriptStore.getState().sessions['hist-merge'];
      expect(session.segments).toHaveLength(1);
      expect(container.querySelector('[contenteditable="true"]')?.textContent).toBe('你好世界');
    });
  });

  it('supports Ctrl+Z undo and Ctrl+Shift+Z / Ctrl+Y redo after clicking merge-with-next button', async () => {
    useTranscriptStore.getState().setEditingSegmentIdForSession('hist-merge', null);

    renderRealVirtuosoEditor();

    const mergeButton = screen.getByRole('button', { name: 'editor.merge_label' });
    fireEvent.click(mergeButton);

    expect(useTranscriptStore.getState().sessions['hist-merge'].segments).toHaveLength(1);
    expect(useTranscriptStore.getState().sessions['hist-merge'].segments[0].text).toContain('你好');
    expect(useTranscriptStore.getState().sessions['hist-merge'].segments[0].text).toContain('世界');

    // Undo via Ctrl+Z restores both segments.
    fireEvent.keyDown(window, { key: 'z', ctrlKey: true });
    expect(useTranscriptStore.getState().sessions['hist-merge'].segments).toHaveLength(2);
    expect(useTranscriptStore.getState().sessions['hist-merge'].segments[0].text).toContain('你好');
    expect(useTranscriptStore.getState().sessions['hist-merge'].segments[1].text).toContain('世界');

    // Redo via Ctrl+Shift+Z merges them again.
    fireEvent.keyDown(window, { key: 'z', ctrlKey: true, shiftKey: true });
    expect(useTranscriptStore.getState().sessions['hist-merge'].segments).toHaveLength(1);

    // Undo again, then Redo via Ctrl+Y.
    fireEvent.keyDown(window, { key: 'z', ctrlKey: true });
    expect(useTranscriptStore.getState().sessions['hist-merge'].segments).toHaveLength(2);

    fireEvent.keyDown(window, { key: 'y', ctrlKey: true });
    expect(useTranscriptStore.getState().sessions['hist-merge'].segments).toHaveLength(1);

    // Entering edit mode after merge-with-next still allows undoing via EditorToolbar / Ctrl+Z.
    act(() => {
      useTranscriptStore.getState().setEditingSegmentIdForSession('hist-merge', '1');
    });
    const undoBtn = await screen.findByRole('button', { name: 'editor.undo' });
    expect((undoBtn as HTMLButtonElement).disabled).toBe(false);
    fireEvent.click(undoBtn);
    await waitFor(() => {
      expect(useTranscriptStore.getState().sessions['hist-merge'].segments).toHaveLength(2);
    });
  });

  it('supports immediate Ctrl+Z undo and Ctrl+Y redo after out-of-order double-Backspace merge', async () => {
    useTranscriptStore.setState((state) => ({
      sessions: {
        ...state.sessions,
        'hist-merge': {
          ...state.sessions['hist-merge'],
          segments: [
            { id: '1', start: 5, end: 7, text: '<p>后段</p>', isFinal: true },
            { id: '2', start: 1, end: 3, text: '<p>先段</p>', isFinal: true },
          ],
          editingSegmentId: '2',
        },
      },
    }));

    const { container } = renderRealVirtuosoEditor();

    const editor = await waitFor(() => getActiveEditor()!);
    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(() => $getRoot().selectStart(), { onUpdate: resolve })
      );
    });

    const input = container.querySelector('[contenteditable="true"]') as HTMLElement;
    fireEvent.keyDown(input, { key: 'Backspace' });
    fireEvent.keyDown(input, { key: 'Backspace' });

    await waitFor(() => {
      expect(container.querySelector('[contenteditable="true"]')?.textContent).toBe('先段后段');
    });

    // Immediate Ctrl+Z must undo the merge rather than undoing the external HTML sync inside Lexical.
    fireEvent.keyDown(container.querySelector('[contenteditable="true"]') as HTMLElement, {
      key: 'z',
      ctrlKey: true,
    });

    await waitFor(() => {
      const session = useTranscriptStore.getState().sessions['hist-merge'];
      expect(session.segments).toHaveLength(2);
      expect(container.querySelector('[contenteditable="true"]')?.textContent).toBe('先段');
    });

    fireEvent.keyDown(container.querySelector('[contenteditable="true"]') as HTMLElement, {
      key: 'y',
      ctrlKey: true,
    });

    await waitFor(() => {
      const session = useTranscriptStore.getState().sessions['hist-merge'];
      expect(session.segments).toHaveLength(1);
      expect(container.querySelector('[contenteditable="true"]')?.textContent).toBe('先段后段');
    });
  });

  it('flushes dirty active editor edits before Replace All so unsaved typing is preserved', async () => {
    useSearchStore.setState({
      isOpen: false,
      isReplaceOpen: false,
      query: '',
      replaceQuery: '',
      caseSensitive: false,
      includeTranslation: false,
      matches: [],
      currentMatchIndex: -1,
    });
    useTranscriptStore.getState().setSegmentsForSession('hist-merge', [
      { id: '1', start: 0, end: 2, text: '<p>foo one</p>', isFinal: true },
      { id: '2', start: 2, end: 4, text: '<p>foo two</p>', isFinal: true },
    ]);
    useTranscriptStore.getState().setEditingSegmentIdForSession('hist-merge', '1');

    const { container } = renderRealVirtuosoEditor();
    const editor = await waitFor(() => getActiveEditor()!);

    // Edit segment 1 without blurring.
    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(
          () => {
            const first = $getRoot().getFirstDescendant();
            if ($isTextNode(first)) {
              first.setTextContent('foo one custom');
            }
          },
          { onUpdate: resolve }
        )
      );
    });

    act(() => {
      useSearchStore.getState().open({ replace: true });
      useSearchStore.getState().setQuery('foo');
      useSearchStore.getState().setReplaceQuery('bar');
    });

    const replaceAllBtn = await screen.findByRole('button', { name: 'search.replace_all' });
    fireEvent.click(replaceAllBtn);

    await waitFor(() => {
      const segments = useTranscriptStore.getState().sessions['hist-merge'].segments;
      expect(segments[0].text).toContain('bar one custom');
      expect(segments[1].text).toContain('bar two');
      expect(container.querySelector('[contenteditable="true"]')?.textContent).toBe(
        'bar one custom'
      );
    });

    useSearchStore.getState().close();
  });
});
