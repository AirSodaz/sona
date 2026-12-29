import { FilePenLine } from 'lucide-react';
import type React from 'react';
import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Button, IconButton } from '../ui/Button';

interface SettingsShortcutInputProps {
  value: string;
  onChange: (newValue: string) => void;
}

export function SettingsShortcutInput({
  value,
  onChange,
}: SettingsShortcutInputProps): React.JSX.Element {
  const [isRecording, setIsRecording] = useState(false);
  const [isEditing, setIsEditing] = useState(false);
  const [tempValue, setTempValue] = useState(value);
  const isRecordingRef = useRef(false);
  const recordButtonRef = useRef<HTMLButtonElement>(null);
  const { t } = useTranslation();

  const updateRecording = (next: boolean) => {
    isRecordingRef.current = next;
    setIsRecording(next);
  };

  // Guarantee Escape cancels recording before modal-level window Escape listeners
  // (e.g. Settings' useFocusTrap/useEscapeKey), even if focus is lost on macOS WKWebView.
  useEffect(() => {
    if (!isRecording) return;

    const handleWindowKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !e.isComposing) {
        e.preventDefault();
        e.stopPropagation();
        e.stopImmediatePropagation();
        isRecordingRef.current = false;
        setIsRecording(false);
      }
    };

    window.addEventListener('keydown', handleWindowKeyDown, true);
    return () => window.removeEventListener('keydown', handleWindowKeyDown, true);
  }, [isRecording]);

  const finalizeShortcut = (e: React.KeyboardEvent) => {
    const keys: string[] = [];

    if (e.ctrlKey || e.key === 'Control') keys.push('Ctrl');
    if (e.altKey || e.key === 'Alt') keys.push('Alt');
    if (e.shiftKey || e.key === 'Shift') keys.push('Shift');
    if (e.metaKey || e.key === 'Meta') keys.push('Meta');

    const isModifier = ['Control', 'Alt', 'Shift', 'Meta'].includes(e.key);

    let mainKey = '';
    if (!isModifier) {
      if (e.code === 'Space' || e.key === ' ') {
        mainKey = 'Space';
      } else if (e.code?.startsWith('Key')) {
        mainKey = e.code.replace('Key', '');
      } else if (e.code?.startsWith('Digit')) {
        mainKey = e.code.replace('Digit', '');
      } else if (e.key && e.key.length === 1) {
        mainKey = e.key.toUpperCase();
      } else if (e.key && e.key !== 'Unidentified' && e.key !== 'Process' && e.key !== 'Dead') {
        mainKey = e.key;
      }
    }

    if (mainKey) {
      keys.push(mainKey);
    }

    const uniqueKeys = Array.from(new Set(keys));
    if (uniqueKeys.length > 0) {
      onChange(uniqueKeys.join(' + '));
      updateRecording(false);
    }
  };

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (!isRecordingRef.current) return;
    e.preventDefault();
    e.stopPropagation();

    // Defensive fallback for direct React synthetic Escape events; native DOM Escape
    // is intercepted earlier by the window capture-phase listener above.
    if (e.key === 'Escape') {
      updateRecording(false);
      return;
    }

    const isModifier = ['Control', 'Alt', 'Shift', 'Meta'].includes(e.key);
    if (!isModifier) {
      finalizeShortcut(e);
    }
  };

  const handleKeyUp = (e: React.KeyboardEvent) => {
    if (!isRecordingRef.current || e.key === 'Escape') return;
    e.preventDefault();
    e.stopPropagation();

    finalizeShortcut(e);
  };

  if (isEditing) {
    return (
      <div style={{ display: 'flex', alignItems: 'center', gap: '4px' }}>
        <input
          type="text"
          className="settings-input-minimal"
          value={tempValue}
          aria-label={t('shortcuts.edit_manually', { defaultValue: 'Edit manually' })}
          onChange={(e) => setTempValue(e.target.value)}
          onBlur={() => {
            onChange(tempValue);
            setIsEditing(false);
          }}
          onKeyDown={(e) => {
            switch (e.key) {
              case 'Enter':
                onChange(tempValue);
                setIsEditing(false);
                break;
              case 'Escape':
                e.preventDefault();
                e.stopPropagation();
                setTempValue(value);
                setIsEditing(false);
                break;
            }
          }}
          autoFocus
          style={{
            width: '120px',
            padding: '4px 8px',
            textAlign: 'center',
          }}
        />
      </div>
    );
  }

  const displayValue = value.trim() || t('shortcuts.not_set', { defaultValue: 'Not set' });

  return (
    <div style={{ display: 'flex', alignItems: 'center', gap: '4px' }}>
      <Button
        ref={recordButtonRef}
        tier={isRecording ? 'primary' : 'secondary'}
        style={{ minWidth: '120px' }}
        onClick={() => {
          // On macOS WKWebView, clicking a <button> does not move keyboard focus by default.
          recordButtonRef.current?.focus();
          updateRecording(true);
        }}
        onKeyDown={handleKeyDown}
        onKeyUp={handleKeyUp}
        onBlur={() => updateRecording(false)}
      >
        {isRecording ? t('common.recording', { defaultValue: 'Recording...' }) : displayValue}
      </Button>
      <IconButton
        tier="ghost"
        size="md"
        icon={<FilePenLine size={16} />}
        onClick={() => {
          setTempValue(value);
          setIsEditing(true);
        }}
        aria-label={t('shortcuts.edit_manually', { defaultValue: 'Edit manually' })}
        tooltipPos="top"
      />
    </div>
  );
}
