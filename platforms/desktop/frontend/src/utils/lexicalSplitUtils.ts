import { $generateHtmlFromNodes } from '@lexical/html';
import {
  $getRoot,
  $getSelection,
  $isElementNode,
  $isLineBreakNode,
  $isRangeSelection,
  $isTextNode,
  $splitNode,
  type ElementNode,
  type LexicalEditor,
  type LexicalNode,
} from 'lexical';

function getNodeTextOffsetLength(node: LexicalNode): number {
  if ($isLineBreakNode(node)) {
    return 1;
  }
  if ($isTextNode(node)) {
    return node.getTextContentSize();
  }
  if ($isElementNode(node)) {
    let total = 0;
    for (const child of node.getChildren()) {
      total += getNodeTextOffsetLength(child);
    }
    return total;
  }
  return node.getTextContentSize();
}

/**
 * Computes the plain-text offset of a collapsed selection anchor within `parentBlock`,
 * counting `LineBreakNode` as length 1 and handling nested element/text anchors.
 */
export function getBlockCaretTextOffset(
  parentBlock: ElementNode,
  anchorType: 'text' | 'element',
  anchorNode: LexicalNode,
  anchorOffset: number
): number | null {
  let offset = 0;

  const walk = (container: ElementNode): boolean => {
    const children = container.getChildren();
    if (anchorType === 'element' && container.getKey() === anchorNode.getKey()) {
      for (let i = 0; i < Math.min(anchorOffset, children.length); i++) {
        offset += getNodeTextOffsetLength(children[i]);
      }
      return true;
    }

    for (const child of children) {
      if (anchorType === 'text' && child.getKey() === anchorNode.getKey()) {
        offset += anchorOffset;
        return true;
      }
      if ($isElementNode(child)) {
        if (walk(child)) {
          return true;
        }
      } else {
        offset += getNodeTextOffsetLength(child);
      }
    }
    return false;
  };

  return walk(parentBlock) ? offset : null;
}

/**
 * Lexical-update-context helper that splits the current paragraph block at a
 * collapsed interior caret and serializes both halves to HTML.
 *
 * Preserves sibling blocks on multi-block editors by placing preceding siblings
 * in `leftHtml` and following siblings in `rightHtml`. Returns `null` without
 * leaving the editor truncated when the selection is invalid or would produce
 * an empty half.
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
  const caretTextOffset = getBlockCaretTextOffset(
    parentBlock,
    anchor.type,
    anchorNode,
    anchorOffset
  );
  if (
    caretTextOffset === null ||
    fullText.slice(0, caretTextOffset).trim().length === 0 ||
    fullText.slice(caretTextOffset).trim().length === 0
  ) {
    return null;
  }

  // Verify the ancestor chain reaches parentBlock before performing any node splits.
  const initialParent = anchorNode.getParent();
  if (anchorNode.getKey() !== parentBlock.getKey()) {
    let cursor: LexicalNode | null = anchorNode;
    while (cursor && cursor.getKey() !== parentBlock.getKey()) {
      cursor = cursor.getParent();
    }
    if (!cursor || !initialParent) return null;
  }

  const liftSplitIndexToBlock = (
    startContainer: ElementNode,
    startSplitIndex: number
  ): number | null => {
    let container: ElementNode = startContainer;
    let childSplitIdx = startSplitIndex;
    while (container.getKey() !== parentBlock.getKey()) {
      const outerParent = container.getParent();
      if (!outerParent) return null;
      const children = container.getChildren();
      const containerPos = outerParent.getChildren().indexOf(container);
      if (containerPos === -1) return null;
      if (childSplitIdx <= 0) {
        childSplitIdx = containerPos;
      } else if (childSplitIdx >= children.length) {
        childSplitIdx = containerPos + 1;
      } else {
        const [leftInline] = $splitNode(container, childSplitIdx);
        if (!leftInline) return null;
        childSplitIdx = outerParent.getChildren().indexOf(leftInline) + 1;
      }
      container = outerParent;
    }
    return childSplitIdx;
  };

  let splitIndex: number | null = null;
  if ($isTextNode(anchorNode) && initialParent) {
    const nodePos = initialParent.getChildren().indexOf(anchorNode);
    if (nodePos === -1) return null;
    const nodeSize = anchorNode.getTextContentSize();
    let localSplitIdx: number;
    if (anchorOffset <= 0) {
      localSplitIdx = nodePos;
    } else if (anchorOffset >= nodeSize) {
      localSplitIdx = nodePos + 1;
    } else {
      const [leftNode] = anchorNode.splitText(anchorOffset);
      localSplitIdx = initialParent.getChildren().indexOf(leftNode) + 1;
    }
    splitIndex = liftSplitIndexToBlock(initialParent, localSplitIdx);
  } else if (anchorNode.getKey() === parentBlock.getKey()) {
    splitIndex = anchorOffset;
  } else if (anchor.type === 'element' && $isElementNode(anchorNode)) {
    splitIndex = liftSplitIndexToBlock(anchorNode, anchorOffset);
  } else if (initialParent) {
    const nodePos = initialParent.getChildren().indexOf(anchorNode);
    if (nodePos === -1) return null;
    splitIndex = liftSplitIndexToBlock(initialParent, nodePos + 1);
  }

  const blockChildren = parentBlock.getChildren();
  if (splitIndex === null || splitIndex <= 0 || splitIndex >= blockChildren.length) return null;

  const root = $getRoot();
  const allBlocks = root.getChildren();
  const blockPos = allBlocks.indexOf(parentBlock);
  const leadingBlocks = blockPos > 0 ? allBlocks.slice(0, blockPos) : [];
  const trailingBlocks = blockPos >= 0 ? allBlocks.slice(blockPos + 1) : [];

  const [leftBlock, rightBlock] = $splitNode(parentBlock, splitIndex);
  if (!leftBlock || !rightBlock) return null;

  // Serialize left half (leading siblings + leftBlock)
  root.clear();
  for (const block of leadingBlocks) {
    root.append(block);
  }
  root.append(leftBlock);
  const leftHtml = $generateHtmlFromNodes(editor, null);

  // Serialize right half (rightBlock + trailing siblings)
  root.clear();
  root.append(rightBlock);
  for (const block of trailingBlocks) {
    root.append(block);
  }
  const rightHtml = $generateHtmlFromNodes(editor, null);

  if (!leftHtml || !rightHtml) {
    // Restore original tree on failure so the live editor is not left truncated.
    root.clear();
    for (const block of leadingBlocks) {
      root.append(block);
    }
    if ($isElementNode(leftBlock) && $isElementNode(rightBlock)) {
      for (const child of rightBlock.getChildren()) {
        leftBlock.append(child);
      }
    }
    root.append(leftBlock);
    for (const block of trailingBlocks) {
      root.append(block);
    }
    return null;
  }

  // Keep only the left half in the live editor; caller inserts rightHtml as the next segment.
  root.clear();
  for (const block of leadingBlocks) {
    root.append(block);
  }
  root.append(leftBlock);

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
