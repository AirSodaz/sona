import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import {
  $createParagraphNode,
  $createTextNode,
  $getRoot,
  $getSelection,
  $isRangeSelection,
  $isTextNode,
  FORMAT_TEXT_COMMAND,
  SELECT_ALL_COMMAND,
} from 'lexical';
import { StrictMode, useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useDialogStore } from '../../../stores/dialogStore';
import { getActiveEditor, setPendingEditorCaret } from '../../../stores/transcriptRuntimeStore';
import { ContextMenuProvider } from '../../context-menu/ContextMenuProvider';
import { useContextMenu } from '../../context-menu/useContextMenu';
import { SegmentEditor } from '../SegmentEditor';

const loggerErrorMock = vi.hoisted(() => vi.fn());

vi.mock('../../../utils/logger', () => ({
  logger: {
    error: loggerErrorMock,
  },
}));

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string) => key,
  }),
  initReactI18next: {
    type: '3rdParty',
    init: () => undefined,
  },
}));

describe('SegmentEditor', () => {
  let onSave: (html: string) => void;
  let onCancel: () => void;
  let onSplit: (leftHtml: string, rightHtml: string) => void;

  beforeEach(() => {
    loggerErrorMock.mockReset();
    Object.defineProperty(Range.prototype, 'getBoundingClientRect', {
      configurable: true,
      value: vi.fn(() => new DOMRect()),
    });
    onSave = vi.fn();
    onCancel = vi.fn();
    onSplit = vi.fn();
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: {
        readText: vi.fn().mockResolvedValue(' pasted'),
        writeText: vi.fn().mockResolvedValue(undefined),
      },
    });
    useDialogStore.setState({
      isOpen: false,
      options: null,
      resolveRef: null,
      checkboxResolveRef: null,
    });
  });

  afterEach(() => {
    vi.useRealTimers();
    useDialogStore.setState({
      isOpen: false,
      options: null,
      resolveRef: null,
      checkboxResolveRef: null,
    });
  });

  function ActiveContext(): React.JSX.Element {
    const { activeContextId } = useContextMenu();
    return <output aria-label="Active context">{activeContextId ?? 'none'}</output>;
  }

  function ReplacementMenuButton({ onReplace }: { onReplace: () => void }): React.JSX.Element {
    const { openContextMenu } = useContextMenu();
    return (
      <button
        type="button"
        onClick={(event) => {
          openContextMenu({
            contextId: 'replacement-menu',
            ariaLabel: 'Replacement menu',
            actions: [{ id: 'replacement', label: 'Replacement', onSelect: vi.fn() }],
            anchor: event.currentTarget,
            point: { x: 40, y: 40 },
            invocation: 'pointer',
          });
          onReplace();
        }}
      >
        Replace editor menu
      </button>
    );
  }

  function renderEditor(initialHtml = 'Hello world', strict = false) {
    const editor = (
      <ContextMenuProvider>
        <SegmentEditor
          segmentId="seg-1"
          initialHtml={initialHtml}
          onSave={onSave}
          onCancel={onCancel}
          onSplit={onSplit}
        />
        <ActiveContext />
      </ContextMenuProvider>
    );
    const result = render(strict ? <StrictMode>{editor}</StrictMode> : editor);
    const input = result.container.querySelector('[contenteditable="true"]') as HTMLDivElement;
    return { ...result, input };
  }

  it('renders a contenteditable element', () => {
    const { input } = renderEditor();
    expect(input).toBeTruthy();
    expect(input.getAttribute('contenteditable')).toBe('true');
  });

  it('calls onSave with HTML on Shift+Enter', async () => {
    const { input } = renderEditor();
    expect(input).toBeTruthy();

    fireEvent.keyDown(input, { key: 'Enter', shiftKey: true });

    expect(onSave).toHaveBeenCalledOnce();
    const savedHtml = vi.mocked(onSave).mock.calls[0][0];
    expect(typeof savedHtml).toBe('string');
    expect(savedHtml.length).toBeGreaterThan(0);
  });

  it('calls onCancel immediately on Escape when text is unchanged', () => {
    const { input } = renderEditor();
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(onCancel).toHaveBeenCalledOnce();
    expect(useDialogStore.getState().isOpen).toBe(false);
  });

  it('confirms before discarding dirty edits on Escape and suppresses blur save during dialog', async () => {
    const { input } = renderEditor();
    const editor = await waitFor(() => getActiveEditor()!);
    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(
          () => {
            const text = $getRoot().getFirstDescendant();
            if ($isTextNode(text)) text.setTextContent('Modified text');
          },
          { onUpdate: resolve }
        )
      );
    });

    fireEvent.keyDown(input, { key: 'Escape' });
    expect(onCancel).not.toHaveBeenCalled();
    expect(useDialogStore.getState().isOpen).toBe(true);

    // Blur while dialog is open must not auto-commit the modified text
    fireEvent.blur(input);
    expect(onSave).not.toHaveBeenCalled();

    // Choosing "Keep editing" keeps the editor open and restores focus
    await act(async () => {
      useDialogStore.getState().close(false);
      await Promise.resolve();
    });
    expect(onCancel).not.toHaveBeenCalled();
    expect(onSave).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(input);

    // Confirming discard cancels without saving
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(useDialogStore.getState().isOpen).toBe(true);
    await act(async () => {
      useDialogStore.getState().close(true);
      await Promise.resolve();
    });
    expect(onCancel).toHaveBeenCalledOnce();
    expect(onSave).not.toHaveBeenCalled();
  });

  it('calls onSplit on Enter at an interior caret', async () => {
    const { input } = renderEditor();
    const editor = await waitFor(() => getActiveEditor()!);
    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(
          () => {
            const text = $getRoot().getFirstDescendant();
            if ($isTextNode(text)) text.select(5, 5);
          },
          { onUpdate: resolve }
        )
      );
    });
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(onSplit).toHaveBeenCalledOnce();
    const [leftHtml, rightHtml] = vi.mocked(onSplit).mock.calls[0];
    expect(leftHtml).toContain('Hello');
    expect(rightHtml).toContain('world');
  });

  it('does not split at the start or end of a segment', async () => {
    const { input } = renderEditor();
    const editor = await waitFor(() => getActiveEditor()!);

    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(
          () => {
            $getRoot().selectStart();
          },
          { onUpdate: resolve }
        )
      );
    });
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(onSplit).not.toHaveBeenCalled();

    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(
          () => {
            $getRoot().selectEnd();
          },
          { onUpdate: resolve }
        )
      );
    });
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(onSplit).not.toHaveBeenCalled();
  });

  it('splits accurately when caret is at offset 0 of a second formatted text node', async () => {
    const { input } = renderEditor('<p>Hello <strong>World</strong>!</p>');
    const editor = await waitFor(() => getActiveEditor()!);

    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(
          () => {
            const textNodes = $getRoot().getAllTextNodes();
            expect(textNodes.length).toBeGreaterThanOrEqual(2);
            // Place caret at offset 0 of the bold "World" node.
            textNodes[1].select(0, 0);
          },
          { onUpdate: resolve }
        )
      );
    });

    fireEvent.keyDown(input, { key: 'Enter' });
    expect(onSplit).toHaveBeenCalledOnce();
    const [leftHtml, rightHtml] = vi.mocked(onSplit).mock.calls[0];
    expect(leftHtml).toContain('Hello');
    expect(leftHtml).not.toContain('World');
    expect(rightHtml).toContain('World');
    expect(rightHtml).toContain('!');
  });

  it('does not trigger merge-with-previous when Backspace is pressed at start of a second paragraph block', async () => {
    const onMergeWithPrev = vi.fn();
    const result = render(
      <ContextMenuProvider>
        <SegmentEditor
          segmentId="seg-multi-block"
          initialHtml="First"
          initialCaret="end"
          canMergeWithPrev
          onSave={onSave}
          onCancel={onCancel}
          onSplit={onSplit}
          onMergeWithPrev={onMergeWithPrev}
        />
      </ContextMenuProvider>
    );
    const input = result.container.querySelector('[contenteditable="true"]') as HTMLDivElement;
    const editor = await waitFor(() => getActiveEditor()!);

    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(
          () => {
            const root = $getRoot();
            const secondP = $createParagraphNode();
            const secondText = $createTextNode('Second');
            secondP.append(secondText);
            root.append(secondP);
            secondText.select(0, 0);
          },
          { onUpdate: resolve }
        )
      );
    });

    fireEvent.keyDown(input, { key: 'Backspace' });
    fireEvent.keyDown(input, { key: 'Backspace' });

    expect(onMergeWithPrev).not.toHaveBeenCalled();
  });

  it('merges with previous segment on double Backspace at block start and disarms on timeout or other keys', async () => {
    const onMergeWithPrev = vi.fn();
    const result = render(
      <ContextMenuProvider>
        <SegmentEditor
          segmentId="seg-merge-prev"
          initialHtml="Second segment"
          initialCaret="start"
          canMergeWithPrev
          onSave={onSave}
          onCancel={onCancel}
          onSplit={onSplit}
          onMergeWithPrev={onMergeWithPrev}
        />
      </ContextMenuProvider>
    );
    const input = result.container.querySelector('[contenteditable="true"]') as HTMLDivElement;

    // Wait for Lexical init before using fake timers
    await waitFor(() => expect(getActiveEditor()).toBeTruthy());
    vi.useFakeTimers();

    // 1st Backspace arms merge; timeout disarms so next Backspace only re-arms
    fireEvent.keyDown(input, { key: 'Backspace' });
    expect(onMergeWithPrev).not.toHaveBeenCalled();
    act(() => {
      vi.advanceTimersByTime(1600);
    });
    fireEvent.keyDown(input, { key: 'Backspace' });
    expect(onMergeWithPrev).not.toHaveBeenCalled();

    // Interrupted by another key -> disarms without merging
    fireEvent.keyDown(input, { key: 'a' });
    fireEvent.keyDown(input, { key: 'Backspace' });
    expect(onMergeWithPrev).not.toHaveBeenCalled();

    // 2nd Backspace while armed triggers merge with current HTML
    fireEvent.keyDown(input, { key: 'Backspace' });
    expect(onMergeWithPrev).toHaveBeenCalledOnce();
    expect(vi.mocked(onMergeWithPrev).mock.calls[0][0]).toContain('Second segment');
  });

  it('ignores double Backspace during IME composition or when canMergeWithPrev is false', async () => {
    const onMergeWithPrev = vi.fn();
    const result = render(
      <ContextMenuProvider>
        <SegmentEditor
          segmentId="seg-no-merge"
          initialHtml="Second segment"
          initialCaret="start"
          canMergeWithPrev={false}
          onSave={onSave}
          onCancel={onCancel}
          onSplit={onSplit}
          onMergeWithPrev={onMergeWithPrev}
        />
      </ContextMenuProvider>
    );
    const input = result.container.querySelector('[contenteditable="true"]') as HTMLDivElement;

    fireEvent.keyDown(input, { key: 'Backspace' });
    fireEvent.keyDown(input, { key: 'Backspace' });
    expect(onMergeWithPrev).not.toHaveBeenCalled();

    result.unmount();

    const imeResult = render(
      <ContextMenuProvider>
        <SegmentEditor
          segmentId="seg-ime-merge"
          initialHtml="Second segment"
          initialCaret="start"
          canMergeWithPrev
          onSave={onSave}
          onCancel={onCancel}
          onSplit={onSplit}
          onMergeWithPrev={onMergeWithPrev}
        />
      </ContextMenuProvider>
    );
    const imeInput = imeResult.container.querySelector(
      '[contenteditable="true"]'
    ) as HTMLDivElement;

    fireEvent.keyDown(imeInput, { key: 'Backspace', isComposing: true });
    fireEvent.keyDown(imeInput, { key: 'Backspace', isComposing: true });
    expect(onMergeWithPrev).not.toHaveBeenCalled();
  });

  it('auto-focuses on mount and respects initialCaret placement', async () => {
    const result = render(
      <ContextMenuProvider>
        <SegmentEditor
          segmentId="seg-start"
          initialHtml="Hello world"
          initialCaret="start"
          onSave={onSave}
          onCancel={onCancel}
          onSplit={onSplit}
        />
      </ContextMenuProvider>
    );
    const input = result.container.querySelector('[contenteditable="true"]') as HTMLDivElement;
    await waitFor(() => expect(document.activeElement).toBe(input));
    const editor = await waitFor(() => getActiveEditor()!);
    await waitFor(() =>
      editor.getEditorState().read(() => {
        const selection = $getSelection();
        expect($isRangeSelection(selection) && selection.anchor.offset === 0).toBe(true);
      })
    );
    result.unmount();

    const offsetResult = render(
      <ContextMenuProvider>
        <SegmentEditor
          segmentId="seg-mid"
          initialHtml="Hello world"
          initialCaret={5}
          onSave={onSave}
          onCancel={onCancel}
          onSplit={onSplit}
        />
      </ContextMenuProvider>
    );
    const offsetEditor = await waitFor(() => getActiveEditor()!);
    await waitFor(() =>
      offsetEditor.getEditorState().read(() => {
        const selection = $getSelection();
        expect($isRangeSelection(selection) && selection.anchor.offset === 5).toBe(true);
      })
    );
    offsetResult.unmount();
  });

  it('ignores Enter, Shift+Enter, Ctrl+Enter, and Escape during IME composition', async () => {
    const onSaveAndNavigate = vi.fn();
    const result = render(
      <ContextMenuProvider>
        <SegmentEditor
          segmentId="seg-ime"
          initialHtml="Hello world"
          onSave={onSave}
          onSaveAndNavigate={onSaveAndNavigate}
          onCancel={onCancel}
          onSplit={onSplit}
        />
      </ContextMenuProvider>
    );
    const input = result.container.querySelector('[contenteditable="true"]') as HTMLDivElement;

    fireEvent.keyDown(input, { key: 'Enter', isComposing: true });
    fireEvent.keyDown(input, { key: 'Enter', shiftKey: true, isComposing: true });
    fireEvent.keyDown(input, { key: 'Enter', ctrlKey: true, isComposing: true });
    fireEvent.keyDown(input, { key: 'Escape', isComposing: true });

    expect(onSave).not.toHaveBeenCalled();
    expect(onSplit).not.toHaveBeenCalled();
    expect(onSaveAndNavigate).not.toHaveBeenCalled();
    expect(onCancel).not.toHaveBeenCalled();
  });

  it('calls onSaveAndNavigate on Ctrl/Cmd+Enter and Ctrl/Cmd+Shift+Enter', () => {
    const onSaveAndNavigate = vi.fn();
    const result = render(
      <ContextMenuProvider>
        <SegmentEditor
          segmentId="seg-nav"
          initialHtml="Hello world"
          onSave={onSave}
          onSaveAndNavigate={onSaveAndNavigate}
          onCancel={onCancel}
          onSplit={onSplit}
        />
      </ContextMenuProvider>
    );
    const input = result.container.querySelector('[contenteditable="true"]') as HTMLDivElement;

    fireEvent.keyDown(input, { key: 'Enter', ctrlKey: true });
    expect(onSaveAndNavigate).toHaveBeenLastCalledWith(expect.any(String), 'next');

    fireEvent.keyDown(input, { key: 'Enter', metaKey: true, shiftKey: true });
    expect(onSaveAndNavigate).toHaveBeenLastCalledWith(expect.any(String), 'prev');
  });

  it('keeps editing open when focus moves to audio player or when window blurs', () => {
    const { input } = renderEditor();
    const audioPlayer = document.createElement('div');
    audioPlayer.className = 'audio-player';
    const playButton = document.createElement('button');
    audioPlayer.appendChild(playButton);
    document.body.appendChild(audioPlayer);

    fireEvent.blur(input, { relatedTarget: playButton });
    expect(onSave).not.toHaveBeenCalled();

    window.dispatchEvent(new Event('blur'));
    fireEvent.blur(input);
    expect(onSave).not.toHaveBeenCalled();

    window.dispatchEvent(new Event('focus'));
    fireEvent.blur(input);
    expect(onSave).toHaveBeenCalledOnce();

    document.body.removeChild(audioPlayer);
  });
  it('toggles strikethrough formatting on Ctrl+Shift+S or Cmd+Shift+S', async () => {
    const { input } = renderEditor();
    const editor = await waitFor(() => getActiveEditor()!);
    const dispatchSpy = vi.spyOn(editor, 'dispatchCommand');

    fireEvent.keyDown(input, { key: 's', ctrlKey: true, shiftKey: true });
    expect(dispatchSpy).toHaveBeenCalledWith(FORMAT_TEXT_COMMAND, 'strikethrough');

    dispatchSpy.mockClear();

    fireEvent.keyDown(input, { key: 'S', metaKey: true, shiftKey: true });
    expect(dispatchSpy).toHaveBeenCalledWith(FORMAT_TEXT_COMMAND, 'strikethrough');
  });

  it('calls onSave with HTML on blur', () => {
    const { input } = renderEditor();
    fireEvent.blur(input);
    expect(onSave).toHaveBeenCalledOnce();
    const savedHtml = vi.mocked(onSave).mock.calls[0][0];
    expect(typeof savedHtml).toBe('string');
    expect(savedHtml.length).toBeGreaterThan(0);
  });

  it('converts old format HTML on initialization', () => {
    const { input } = renderEditor('<b>Hello</b> <i>World</i>');
    expect(input).toBeTruthy();
  });

  it('does not call onSave for regular key presses', () => {
    const { input } = renderEditor();
    fireEvent.keyDown(input, { key: 'a' });
    fireEvent.keyDown(input, { key: 'b' });
    fireEvent.keyDown(input, { key: ' ' });
    expect(onSave).not.toHaveBeenCalled();
  });

  it('opens the editing menu from pointer and keyboard context-menu triggers', async () => {
    const { input } = renderEditor();

    fireEvent.contextMenu(input, { clientX: 32, clientY: 48 });
    expect(screen.getByLabelText('Active context').textContent).toBe('editor:editing:seg-1');
    screen.getByRole('menu', { name: 'editor.context_menu_label' });
    expect(
      (screen.getByRole('menuitem', { name: 'common.cut' }) as HTMLButtonElement).disabled
    ).toBe(true);
    expect(
      (screen.getByRole('menuitem', { name: 'common.copy' }) as HTMLButtonElement).disabled
    ).toBe(true);
    expect(
      (screen.getByRole('menuitem', { name: 'common.paste' }) as HTMLButtonElement).disabled
    ).toBe(false);

    fireEvent.keyDown(screen.getByRole('menu'), { key: 'Escape' });
    fireEvent.keyDown(input, { key: 'F10', shiftKey: true });
    screen.getByRole('menu');
    fireEvent.keyDown(screen.getByRole('menu'), { key: 'Escape' });
    fireEvent.keyDown(input, { key: 'ContextMenu' });
    screen.getByRole('menu');
  });

  it('copies and cuts the captured selection as plain text', async () => {
    const { input } = renderEditor();
    const editor = await waitFor(() => {
      const activeEditor = getActiveEditor();
      expect(activeEditor).toBeTruthy();
      return activeEditor!;
    });
    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(
          () => {
            const text = $getRoot().getFirstDescendant();
            if ($isTextNode(text)) text.select(0, 5);
          },
          { onUpdate: resolve }
        )
      );
    });

    fireEvent.contextMenu(input, { clientX: 12, clientY: 12 });
    fireEvent.click(screen.getByRole('menuitem', { name: 'common.copy' }));
    await waitFor(() => expect(navigator.clipboard.writeText).toHaveBeenCalledWith('Hello'));

    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(
          () => {
            const text = $getRoot().getFirstDescendant();
            if ($isTextNode(text)) text.select(0, 5);
          },
          { onUpdate: resolve }
        )
      );
    });
    fireEvent.contextMenu(input, { clientX: 12, clientY: 12 });
    fireEvent.click(screen.getByRole('menuitem', { name: 'common.cut' }));
    await waitFor(() => expect(input.textContent).toBe(' world'));
  });

  it('pastes plain text and exposes select and formatting actions', async () => {
    const { input } = renderEditor();
    const editor = await waitFor(() => getActiveEditor()!);
    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(
          () => {
            const text = $getRoot().getFirstDescendant();
            if ($isTextNode(text)) text.selectEnd();
          },
          { onUpdate: resolve }
        )
      );
    });

    fireEvent.contextMenu(input, { clientX: 12, clientY: 12 });
    expect(
      (screen.getByRole('menuitem', { name: 'common.select_all' }) as HTMLButtonElement).disabled
    ).toBe(false);
    expect(
      (screen.getByRole('menuitem', { name: 'editor.bold' }) as HTMLButtonElement).disabled
    ).toBe(false);
    expect(
      (screen.getByRole('menuitem', { name: 'editor.italic' }) as HTMLButtonElement).disabled
    ).toBe(false);
    expect(
      (screen.getByRole('menuitem', { name: 'editor.underline' }) as HTMLButtonElement).disabled
    ).toBe(false);
    expect(
      (screen.getByRole('menuitem', { name: 'editor.strikethrough' }) as HTMLButtonElement).disabled
    ).toBe(false);
    fireEvent.click(screen.getByRole('menuitem', { name: 'common.paste' }));

    await waitFor(() => expect(input.textContent).toBe('Hello world pasted'));
  });

  it('dispatches select-all and formatting commands after restoring editor focus', async () => {
    const { input } = renderEditor();
    const editor = await waitFor(() => getActiveEditor()!);
    const focusSpy = vi.spyOn(input, 'focus');
    const dispatchSpy = vi.spyOn(editor, 'dispatchCommand');

    fireEvent.contextMenu(input, { clientX: 12, clientY: 12 });
    fireEvent.click(screen.getByRole('menuitem', { name: 'common.select_all' }));
    await waitFor(() =>
      expect(dispatchSpy).toHaveBeenCalledWith(SELECT_ALL_COMMAND, expect.any(KeyboardEvent))
    );
    expect(focusSpy).toHaveBeenCalled();
    await waitFor(() =>
      editor.getEditorState().read(() => {
        expect($getSelection()?.getTextContent()).toBe('Hello world');
      })
    );

    for (const format of ['bold', 'italic', 'underline', 'strikethrough'] as const) {
      fireEvent.contextMenu(input, { clientX: 12, clientY: 12 });
      fireEvent.click(screen.getByRole('menuitem', { name: `editor.${format}` }));
      await waitFor(() => expect(dispatchSpy).toHaveBeenCalledWith(FORMAT_TEXT_COMMAND, format));
      await waitFor(() =>
        editor.getEditorState().read(() => {
          const selection = $getSelection();
          expect($isRangeSelection(selection) && selection.hasFormat(format)).toBe(true);
        })
      );
    }
  });

  it('serializes strikethrough and code formatting into saved HTML', async () => {
    const { input } = renderEditor();
    const editor = await waitFor(() => getActiveEditor()!);

    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(
          () => {
            const text = $getRoot().getFirstDescendant();
            if ($isTextNode(text)) text.select(6, 11);
          },
          { onUpdate: resolve }
        )
      );
    });

    await act(async () => {
      editor.dispatchCommand(FORMAT_TEXT_COMMAND, 'strikethrough');
      editor.dispatchCommand(FORMAT_TEXT_COMMAND, 'code');
    });

    fireEvent.blur(input);

    expect(onSave).toHaveBeenCalledOnce();
    const savedHtml = vi.mocked(onSave).mock.calls[0][0];
    expect(savedHtml).toContain('<s>');
    expect(savedHtml).toContain('<code');
    const container = document.createElement('div');
    container.innerHTML = savedHtml;
    expect(container.textContent?.trim()).toBe('Hello world');
  });

  it('restores strikethrough and code formats from saved HTML', async () => {
    renderEditor('<p>Hello <s>world</s> <code>x=1</code></p>');
    const editor = await waitFor(() => getActiveEditor()!);

    await waitFor(() =>
      editor.getEditorState().read(() => {
        const texts = $getRoot().getAllTextNodes();
        expect(texts.map((node) => node.getTextContent())).toEqual(['Hello ', 'world', ' ', 'x=1']);
        expect(texts[1].hasFormat('strikethrough')).toBe(true);
        expect(texts[1].hasFormat('code')).toBe(false);
        expect(texts[3].hasFormat('code')).toBe(true);
        expect(texts[3].hasFormat('strikethrough')).toBe(false);
      })
    );
  });

  it('keeps text unchanged and logs when cutting cannot write to the clipboard', async () => {
    const cutError = new Error('clipboard denied');
    vi.mocked(navigator.clipboard.writeText).mockRejectedValueOnce(cutError);
    const { input } = renderEditor();
    const editor = await waitFor(() => getActiveEditor()!);
    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(
          () => {
            const text = $getRoot().getFirstDescendant();
            if ($isTextNode(text)) text.select(0, 5);
          },
          { onUpdate: resolve }
        )
      );
    });

    fireEvent.contextMenu(input, { clientX: 12, clientY: 12 });
    fireEvent.click(screen.getByRole('menuitem', { name: 'common.cut' }));

    await waitFor(() =>
      expect(loggerErrorMock).toHaveBeenCalledWith(
        '[SegmentEditorContextMenu] Failed to cut text:',
        cutError
      )
    );
    expect(input.textContent).toBe('Hello world');
  });

  it('keeps asynchronous paste usable under StrictMode effect replay', async () => {
    const { input } = renderEditor('Hello world', true);
    const editor = await waitFor(() => {
      const activeEditor = getActiveEditor();
      expect(activeEditor).toBeTruthy();
      return activeEditor!;
    });
    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(
          () => {
            const text = $getRoot().getFirstDescendant();
            if ($isTextNode(text)) text.selectEnd();
          },
          { onUpdate: resolve }
        )
      );
    });

    fireEvent.contextMenu(input, { clientX: 12, clientY: 12 });
    fireEvent.click(screen.getByRole('menuitem', { name: 'common.paste' }));

    await waitFor(() => expect(input.textContent).toBe('Hello world pasted'));
  });

  it('pastes at the captured selection when a newer menu changes the live selection', async () => {
    let resolveRead!: (text: string) => void;
    vi.mocked(navigator.clipboard.readText).mockReturnValue(
      new Promise((resolve) => {
        resolveRead = resolve;
      })
    );
    const { input } = renderEditor();
    const editor = await waitFor(() => getActiveEditor()!);
    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(
          () => {
            const text = $getRoot().getFirstDescendant();
            if ($isTextNode(text)) text.selectEnd();
          },
          { onUpdate: resolve }
        )
      );
    });

    fireEvent.contextMenu(input, { clientX: 12, clientY: 12 });
    fireEvent.click(screen.getByRole('menuitem', { name: 'common.paste' }));
    await act(async () => {
      await Promise.resolve();
    });
    await act(async () => {
      await new Promise<void>((resolve) =>
        editor.update(
          () => {
            const text = $getRoot().getFirstDescendant();
            if ($isTextNode(text)) text.selectStart();
          },
          { onUpdate: resolve }
        )
      );
    });
    fireEvent.contextMenu(input, { clientX: 24, clientY: 24 });

    resolveRead(' captured');
    await waitFor(() => expect(input.textContent).toBe('Hello world captured'));
  });

  it('restores editor focus when reading the clipboard fails', async () => {
    const pasteError = new Error('clipboard denied');
    vi.mocked(navigator.clipboard.readText).mockRejectedValueOnce(pasteError);
    const { input } = renderEditor();

    fireEvent.contextMenu(input, { clientX: 12, clientY: 12 });
    fireEvent.click(screen.getByRole('menuitem', { name: 'common.paste' }));

    await waitFor(() =>
      expect(loggerErrorMock).toHaveBeenCalledWith(
        '[SegmentEditorContextMenu] Failed to paste text:',
        pasteError
      )
    );
    await waitFor(() => expect(document.activeElement).toBe(input));
  });

  it('closes an open menu when the editor unmounts without committing stale content', () => {
    const result = renderEditor();
    fireEvent.contextMenu(result.input, { clientX: 12, clientY: 12 });
    screen.getByRole('menu');

    result.rerender(
      <ContextMenuProvider>
        <ActiveContext />
      </ContextMenuProvider>
    );

    expect(screen.queryByRole('menu')).toBeNull();
    expect(screen.getByLabelText('Active context').textContent).toBe('none');
    expect(onSave).not.toHaveBeenCalled();
  });

  it('does not close a replacement menu when the previous editor unmounts in the same batch', () => {
    function ReplacementHarness(): React.JSX.Element {
      const [showEditor, setShowEditor] = useState(true);
      return (
        <ContextMenuProvider>
          {showEditor && (
            <SegmentEditor
              segmentId="seg-1"
              initialHtml="Hello world"
              onSave={onSave}
              onCancel={onCancel}
              onSplit={onSplit}
            />
          )}
          <ReplacementMenuButton onReplace={() => setShowEditor(false)} />
          <ActiveContext />
        </ContextMenuProvider>
      );
    }

    const { container } = render(<ReplacementHarness />);
    const input = container.querySelector('[contenteditable="true"]') as HTMLDivElement;
    fireEvent.contextMenu(input, { clientX: 12, clientY: 12 });

    fireEvent.click(screen.getByRole('button', { name: 'Replace editor menu' }));

    screen.getByRole('menu', { name: 'Replacement menu' });
    expect(screen.getByLabelText('Active context').textContent).toBe('replacement-menu');
  });

  it('suppresses blur saving while the menu is open and commits on outside close', () => {
    const { input } = renderEditor();
    fireEvent.contextMenu(input, { clientX: 12, clientY: 12 });
    fireEvent.blur(input);
    expect(onSave).not.toHaveBeenCalled();

    fireEvent.keyDown(screen.getByRole('menu'), { key: 'Escape' });
    expect(onSave).not.toHaveBeenCalled();

    fireEvent.contextMenu(input, { clientX: 12, clientY: 12 });
    fireEvent.pointerDown(document.body);
    expect(onSave).toHaveBeenCalledOnce();
  });

  it('does not focus or mutate after an asynchronous paste finishes post-unmount', async () => {
    let resolveRead!: (text: string) => void;
    vi.mocked(navigator.clipboard.readText).mockReturnValue(
      new Promise((resolve) => {
        resolveRead = resolve;
      })
    );
    const { input, unmount } = renderEditor();
    const editor = await waitFor(() => getActiveEditor()!);
    const focusSpy = vi.spyOn(input, 'focus');
    const dispatchSpy = vi.spyOn(editor, 'dispatchCommand');

    fireEvent.contextMenu(input, { clientX: 12, clientY: 12 });
    fireEvent.click(screen.getByRole('menuitem', { name: 'common.paste' }));
    unmount();
    focusSpy.mockClear();
    dispatchSpy.mockClear();
    resolveRead('late paste');
    await Promise.resolve();
    await Promise.resolve();

    expect(focusSpy).not.toHaveBeenCalled();
    expect(dispatchSpy).not.toHaveBeenCalled();
  });

  it('does not clear a newer active editor when an older editor unmounts', async () => {
    const first = renderEditor('First editor');
    const firstEditor = await waitFor(() => getActiveEditor()!);
    expect(firstEditor).toBeTruthy();

    const second = renderEditor('Second editor');
    const secondEditor = await waitFor(() => {
      const active = getActiveEditor();
      expect(active).not.toBe(firstEditor);
      return active!;
    });
    expect(secondEditor).toBeTruthy();

    first.unmount();
    expect(getActiveEditor()).toBe(secondEditor);

    second.unmount();
    expect(getActiveEditor()).toBeNull();
  });

  it('consumes pending caret when initialHtml updates externally on the same mounted segment', async () => {
    const view = render(
      <ContextMenuProvider>
        <SegmentEditor
          segmentId="seg-sync-caret"
          sessionId="sess-1"
          initialHtml="Hello world"
          onSave={onSave}
          onCancel={onCancel}
          onSplit={onSplit}
        />
      </ContextMenuProvider>
    );
    const editor = await waitFor(() => getActiveEditor()!);

    setPendingEditorCaret('seg-sync-caret', 3, 'sess-1');
    view.rerender(
      <ContextMenuProvider>
        <SegmentEditor
          segmentId="seg-sync-caret"
          sessionId="sess-1"
          initialHtml="Updated text"
          onSave={onSave}
          onCancel={onCancel}
          onSplit={onSplit}
        />
      </ContextMenuProvider>
    );

    await waitFor(() => {
      let caretOffset: number | null = null;
      editor.getEditorState().read(() => {
        const selection = $getSelection();
        if ($isRangeSelection(selection) && selection.isCollapsed()) {
          caretOffset = selection.anchor.offset;
        }
      });
      expect(caretOffset).toBe(3);
    });
  });
});
