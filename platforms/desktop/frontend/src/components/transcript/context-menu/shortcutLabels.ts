import { isMacPlatform } from '../../../utils/platform';

export type EditorShortcutKey =
  'cut' | 'copy' | 'paste' | 'selectAll' | 'bold' | 'italic' | 'underline' | 'strikethrough';

const SHORTCUT_KEYS: Record<EditorShortcutKey, string> = {
  cut: 'X',
  copy: 'C',
  paste: 'V',
  selectAll: 'A',
  bold: 'B',
  italic: 'I',
  underline: 'U',
  strikethrough: 'Shift+S',
};

export function getEditorShortcut(key: EditorShortcutKey): string {
  const modifier = isMacPlatform() ? 'Cmd' : 'Ctrl';
  return `${modifier}+${SHORTCUT_KEYS[key]}`;
}
