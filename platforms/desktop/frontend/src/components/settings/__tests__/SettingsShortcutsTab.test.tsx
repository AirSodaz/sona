import { render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { setTestConfig } from '../../../test-utils/configTestUtils';
import { SettingsShortcutsTab } from '../SettingsShortcutsTab';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string) => key,
  }),
}));

describe('SettingsShortcutsTab', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    setTestConfig({
      liveRecordShortcut: 'Ctrl + Space',
    });
  });

  it('keeps only generic shortcut references and removes voice typing controls', () => {
    const { container } = render(<SettingsShortcutsTab />);

    screen.getByText('shortcuts.record_start_stop');
    screen.getByText('shortcuts.editor_strikethrough');
    screen.getByText('Ctrl + Shift + S');
    const editorSection = container.querySelector('#settings-shortcut-editor') as HTMLElement;
    expect(editorSection).not.toBeNull();
    within(editorSection).getByText('shortcuts.editor_split_segment');
    within(editorSection).getByText('Enter');
    within(editorSection).getByText('shortcuts.editor_save_exit');
    within(editorSection).getByText('shortcuts.editor_merge_prev');
    within(editorSection).getByText('shortcuts.editor_undo_redo');
    screen.getByText('shortcuts.find_and_replace');
    screen.getByText('shortcuts.play_pause_while_editing');
    expect(screen.queryByText('settings.enable_voice_typing')).toBeNull();
    expect(screen.queryByText('settings.voice_typing_shortcut')).toBeNull();
    expect(screen.queryByText('settings.voice_typing_mode')).toBeNull();
  });
});
