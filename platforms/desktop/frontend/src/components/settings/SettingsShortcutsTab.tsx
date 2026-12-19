import { FilePenLine, Mic, Play, Search } from 'lucide-react';
import React from 'react';
import { useTranslation } from 'react-i18next';
import { useSetConfig, useShortcutConfig } from '../../stores/configStore';
import { KeyboardIcon } from '../Icons';
import {
  SettingsItem,
  SettingsPageHeader,
  SettingsSection,
  SettingsTabContainer,
} from './SettingsLayout';
import { SettingsShortcutInput } from './SettingsShortcutInput';

interface ShortcutItem {
  id?: string;
  targetId?: string;
  key: string;
  description: string;
  editable?: boolean;
}

interface ShortcutSection {
  id?: string;
  title: string;
  icon?: React.JSX.Element;
  items: ShortcutItem[];
}

export function SettingsShortcutsTab(): React.JSX.Element {
  const { t } = useTranslation();
  const config = useShortcutConfig();
  const updateConfig = useSetConfig();
  const isMac =
    typeof navigator !== 'undefined' &&
    /Mac|iPhone|iPad|iPod/i.test(navigator.platform || navigator.userAgent);
  const modKey = isMac ? 'Cmd' : 'Ctrl';
  const seekEditingKey = isMac ? 'Ctrl + Alt + ← / Ctrl + Alt + →' : 'Alt + ← / Alt + →';
  const replaceShortcutKey = isMac ? 'Cmd + Option + F' : 'Ctrl + H';
  const undoRedoKey = isMac ? 'Cmd + Z / Cmd + Shift + Z' : 'Ctrl + Z / Ctrl + Y';

  const sections: ShortcutSection[] = [
    {
      title: t('shortcuts.section_live'),
      icon: <Mic size={20} />,
      items: [
        {
          id: 'liveRecordShortcut',
          targetId: 'settings-shortcut-record',
          key: config.liveRecordShortcut || 'Ctrl + Space',
          description: t('shortcuts.record_start_stop'),
          editable: true,
        },
        {
          id: 'livePauseShortcut',
          targetId: 'settings-shortcut-pause',
          key: 'Space',
          description: t('shortcuts.record_pause_resume'),
        },
      ],
    },
    {
      id: 'settings-shortcut-playback',
      title: t('shortcuts.section_playback'),
      icon: <Play size={20} />,
      items: [
        { key: 'Space / K', description: t('shortcuts.play_pause') },
        {
          key: '← / →',
          description: `${t('shortcuts.seek_backward')} / ${t('shortcuts.seek_forward')}`,
        },
        {
          key: '↑ / ↓',
          description: `${t('shortcuts.volume_up')} / ${t('shortcuts.volume_down')}`,
        },
        { key: 'M', description: t('shortcuts.toggle_mute') },
        {
          key: 'Alt + K',
          description: t('shortcuts.play_pause_while_editing', {
            defaultValue: 'Play / pause while editing',
          }),
        },
        {
          key: seekEditingKey,
          description: t('shortcuts.seek_while_editing', {
            defaultValue: 'Seek backward / forward 3s while editing',
          }),
        },
      ],
    },
    {
      id: 'settings-shortcut-search',
      title: t('shortcuts.section_search'),
      icon: <Search size={20} />,
      items: [
        {
          key: `${modKey} + F`,
          description: t('shortcuts.find_current_context', {
            defaultValue: 'Find in current context',
          }),
        },
        {
          key: replaceShortcutKey,
          description: t('shortcuts.find_and_replace', {
            defaultValue: 'Find and replace in transcript',
          }),
        },
        {
          key: 'Enter / Shift + Enter',
          description: t('shortcuts.next_prev_transcript_match', {
            defaultValue: 'Next / previous transcript match',
          }),
        },
        {
          key: '↑ / ↓',
          description: t('shortcuts.navigate_workspace_results', {
            defaultValue: 'Navigate workspace search results',
          }),
        },
        {
          key: 'Esc',
          description: t('shortcuts.clear_or_close_search', {
            defaultValue: 'Clear or close current search',
          }),
        },
      ],
    },
    {
      id: 'settings-shortcut-editor',
      title: t('shortcuts.section_editor'),
      icon: <FilePenLine size={20} />,
      items: [
        { key: `${modKey} + B`, description: t('shortcuts.editor_bold') },
        { key: `${modKey} + I`, description: t('shortcuts.editor_italic') },
        { key: `${modKey} + U`, description: t('shortcuts.editor_underline') },
        { key: `${modKey} + Shift + S`, description: t('shortcuts.editor_strikethrough') },
        { key: 'Enter', description: t('shortcuts.editor_split_segment') },
        {
          key: 'Shift + Enter',
          description: t('shortcuts.editor_save_exit', {
            defaultValue: 'Save and exit editing',
          }),
        },
        {
          key: `${modKey} + Enter / ${modKey} + Shift + Enter`,
          description: t('shortcuts.editor_save_navigate', {
            defaultValue: 'Save and edit next / previous segment',
          }),
        },
        {
          key: 'Backspace × 2',
          description: t('shortcuts.editor_merge_prev', {
            defaultValue: 'Merge with previous segment (at start)',
          }),
        },
        {
          key: undoRedoKey,
          description: t('shortcuts.editor_undo_redo', {
            defaultValue: 'Undo / redo transcript changes',
          }),
        },
        {
          key: 'Esc',
          description: t('shortcuts.editor_cancel', {
            defaultValue: 'Cancel editing (confirms if modified)',
          }),
        },
      ],
    },
  ];
  return (
    <SettingsTabContainer id="settings-panel-shortcuts" ariaLabelledby="settings-tab-shortcuts">
      <SettingsPageHeader
        icon={<KeyboardIcon width={28} height={28} />}
        title={t('shortcuts.title')}
        description={t('settings.shortcuts_description')}
      />

      {sections.map((section) => (
        <SettingsSection
          id={section.id}
          key={section.title}
          title={section.title}
          icon={section.icon}
        >
          {section.items.map((item) => (
            <SettingsItem
              id={item.targetId}
              key={item.id || item.description}
              title={item.description}
            >
              {item.editable && item.id === 'liveRecordShortcut' ? (
                <SettingsShortcutInput
                  value={config.liveRecordShortcut || 'Ctrl + Space'}
                  onChange={(val) => updateConfig({ liveRecordShortcut: val })}
                />
              ) : (
                <div
                  className="shortcut-keys"
                  style={{ display: 'flex', gap: '4px', alignItems: 'center', flexWrap: 'wrap' }}
                >
                  {item.key.split(' / ').map((k, kIndex, arr) => (
                    <React.Fragment key={`${item.id || item.description}-${k}`}>
                      <kbd className="kbd">{k}</kbd>
                      {kIndex < arr.length - 1 && <span className="text-muted mx-1">/</span>}
                    </React.Fragment>
                  ))}
                </div>
              )}
            </SettingsItem>
          ))}
        </SettingsSection>
      ))}

      <style>{`
                .kbd {
                    background: var(--color-bg-secondary);
                    border: 1px solid var(--color-border);
                    border-radius: 6px;
                    padding: 4px 8px;
                    font-family: var(--font-mono, monospace);
                    font-size: 0.85rem;
                    color: var(--color-text-primary);
                    box-shadow: 0 1px 2px rgba(0,0,0,0.05), inset 0 -1px 0 var(--color-border);
                    min-width: 24px;
                    text-align: center;
                    font-weight: 500;
                }
                .text-muted { color: var(--color-text-muted); }
                .mx-1 { margin-left: 0.25rem; margin-right: 0.25rem; }
            `}</style>
    </SettingsTabContainer>
  );
}

export default SettingsShortcutsTab;
