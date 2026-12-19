import { $generateHtmlFromNodes } from '@lexical/html';
import {
  $getSelection,
  $isRangeSelection,
  $isTextNode,
  $splitNode,
  type LexicalEditor,
} from 'lexical';

/**
 * Lexical-update-context helper that splits the current paragraph block at a
 * collapsed interior caret and serializes both halves to HTML.
 *
 * Restores the editor tree with only the left block before returning.
 * Returns `null` when the selection is invalid or would produce an empty half.
 */
export function $splitCurrentBlockToHtml(
  editor: LexicalEditor
): { leftHtml: string; rightHtml: string } | null {
  const selection = $getSelection();
  if (!$isRangeSelection(selection) || !selection.isCollapsed()) return null;

  const anchor = selection.anchor;
  const anchorNode = anchor.getNode();
  const parentBlock = anchorNode.getTopLevelElementOrThrow();
  const anchorOffset = anchor.offset;

  const fullText = parentBlock.getTextContent();
  let caretTextOffset = 0;
  if (anchor.type === 'text') {
    for (const textNode of parentBlock.getAllTextNodes()) {
      if (textNode.getKey() === anchorNode.getKey()) {
        caretTextOffset += anchorOffset;
        break;
      }
      caretTextOffset += textNode.getTextContentSize();
    }
  } else {
    const children = parentBlock.getChildren();
    for (let i = 0; i < Math.min(anchorOffset, children.length); i++) {
      caretTextOffset += children[i].getTextContentSize();
    }
  }

  if (
    fullText.slice(0, caretTextOffset).trim().length === 0 ||
    fullText.slice(caretTextOffset).trim().length === 0
  ) {
    return null;
  }

  let splitIndex = -1;
  if ($isTextNode(anchorNode)) {
    const nodeSize = anchorNode.getTextContentSize();
    if (anchorOffset <= 0) {
      splitIndex = parentBlock.getChildren().indexOf(anchorNode);
    } else if (anchorOffset >= nodeSize) {
      splitIndex = parentBlock.getChildren().indexOf(anchorNode) + 1;
    } else {
      const [leftNode] = anchorNode.splitText(anchorOffset);
      splitIndex = parentBlock.getChildren().indexOf(leftNode) + 1;
    }
  } else if (anchorNode.getKey() === parentBlock.getKey()) {
    splitIndex = anchorOffset;
  } else {
    const rightSibling = anchorNode.getNextSibling();
    const blockChildren = parentBlock.getChildren();
    splitIndex = rightSibling ? blockChildren.indexOf(rightSibling) : blockChildren.length;
  }

  const blockChildren = parentBlock.getChildren();
  if (splitIndex <= 0 || splitIndex >= blockChildren.length) return null;

  const [leftBlock, rightBlock] = $splitNode(parentBlock, splitIndex);
  if (!leftBlock || !rightBlock) return null;

  const root = leftBlock.getParentOrThrow();

  rightBlock.remove();
  const leftHtml = $generateHtmlFromNodes(editor, null);

  leftBlock.remove();
  root.append(rightBlock);
  const rightHtml = $generateHtmlFromNodes(editor, null);

  root.clear();
  root.append(leftBlock);

  if (!leftHtml || !rightHtml) return null;
  return { leftHtml, rightHtml };
}

/**
 * Splits a paragraph block at the current collapsed caret position and
 * serializes both halves to HTML.
 *
 * After splitting, the editor tree is restored with only the left block,
 * preserving the current segment's content. The caller is responsible for
 * inserting the right block as a new segment.
 *
 * Returns `null` when the selection is invalid or the caret is at a boundary
 * where a split would produce an empty left or right half.
 */
export function serializeSplitBlocks(
  editor: LexicalEditor
): { leftHtml: string; rightHtml: string } | null {
  let result: { leftHtml: string; rightHtml: string } | null = null;

  editor.update(
    () => {
      result = $splitCurrentBlockToHtml(editor);
    },
    { discrete: true }
  );

  return result;
}
