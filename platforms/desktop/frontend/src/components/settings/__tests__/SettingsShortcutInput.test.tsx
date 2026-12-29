import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { SettingsShortcutInput } from '../SettingsShortcutInput';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (_key: string, options?: { defaultValue?: string }) => options?.defaultValue ?? _key,
  }),
}));

describe('SettingsShortcutInput', () => {
  it('labels the manual edit button and edit input', () => {
    render(<SettingsShortcutInput value="Ctrl + Space" onChange={vi.fn()} />);

    const editButton = screen.getByRole('button', { name: 'Edit manually' });
    fireEvent.focus(editButton);
    expect(screen.getByRole('tooltip').textContent).toBe('Edit manually');

    fireEvent.click(editButton);

    screen.getByRole('textbox', { name: 'Edit manually' });
  });

  it('focuses the record button on click and cancels recording on Escape without triggering window Escape listeners', () => {
    const onChange = vi.fn();
    const onWindowEscape = vi.fn();
    const handleWindowKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        onWindowEscape();
      }
    };
    window.addEventListener('keydown', handleWindowKeyDown);

    try {
      render(<SettingsShortcutInput value="Ctrl + Space" onChange={onChange} />);

      const recordButton = screen.getByRole('button', { name: 'Ctrl + Space' });
      fireEvent.click(recordButton);

      expect(document.activeElement).toBe(recordButton);
      expect(screen.getByRole('button', { name: 'Recording...' })).toBeDefined();

      // Simulate Escape dispatched on document.body (e.g. macOS WKWebView focus fallback).
      fireEvent.keyDown(document.body, { key: 'Escape' });

      expect(screen.getByRole('button', { name: 'Ctrl + Space' })).toBeDefined();
      expect(onWindowEscape).not.toHaveBeenCalled();
      expect(onChange).not.toHaveBeenCalled();

      // Once recording has stopped, Escape reaches modal-level window listeners normally.
      fireEvent.keyDown(document.body, { key: 'Escape' });
      expect(onWindowEscape).toHaveBeenCalledTimes(1);
    } finally {
      window.removeEventListener('keydown', handleWindowKeyDown);
    }
  });
});
