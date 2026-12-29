import { act, fireEvent, render, screen } from '@testing-library/react';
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
      const escapeEvent = new KeyboardEvent('keydown', {
        key: 'Escape',
        bubbles: true,
        cancelable: true,
      });
      act(() => {
        document.body.dispatchEvent(escapeEvent);
      });

      expect(escapeEvent.defaultPrevented).toBe(true);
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

  it('does not save Escape when Escape keyup fires immediately after keydown while recording', () => {
    const onChange = vi.fn();
    render(<SettingsShortcutInput value="Ctrl + Space" onChange={onChange} />);

    const recordButton = screen.getByRole('button', { name: 'Ctrl + Space' });
    fireEvent.click(recordButton);

    // Fire keydown and keyup back-to-back without yielding between them.
    act(() => {
      recordButton.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })
      );
      recordButton.dispatchEvent(
        new KeyboardEvent('keyup', { key: 'Escape', bubbles: true, cancelable: true })
      );
    });

    expect(onChange).not.toHaveBeenCalled();
  });

  it('records shortcuts normally while active and cleans up window Escape listener on blur and unmount', () => {
    const onChange = vi.fn();
    const onWindowEscape = vi.fn();
    const handleWindowKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        onWindowEscape();
      }
    };
    window.addEventListener('keydown', handleWindowKeyDown);

    try {
      const { unmount } = render(
        <SettingsShortcutInput value="Ctrl + Space" onChange={onChange} />
      );

      const recordButton = screen.getByRole('button', { name: 'Ctrl + Space' });
      fireEvent.click(recordButton);

      // Non-Escape shortcuts still record normally.
      fireEvent.keyDown(recordButton, { key: 'k', code: 'KeyK', ctrlKey: true });
      expect(onChange).toHaveBeenCalledWith('Ctrl + K');

      // Blur while recording removes capture listener so Escape reaches window listeners.
      fireEvent.click(recordButton);
      fireEvent.blur(recordButton);
      fireEvent.keyDown(document.body, { key: 'Escape' });
      expect(onWindowEscape).toHaveBeenCalledTimes(1);

      // Unmount while recording also cleans up capture listener.
      fireEvent.click(recordButton);
      unmount();
      fireEvent.keyDown(document.body, { key: 'Escape' });
      expect(onWindowEscape).toHaveBeenCalledTimes(2);
    } finally {
      window.removeEventListener('keydown', handleWindowKeyDown);
    }
  });

  it('cancels manual edit mode on Escape without triggering window Escape listeners', () => {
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

      fireEvent.click(screen.getByRole('button', { name: 'Edit manually' }));
      const input = screen.getByRole('textbox', { name: 'Edit manually' });
      fireEvent.change(input, { target: { value: 'Alt + K' } });

      const escapeEvent = new KeyboardEvent('keydown', {
        key: 'Escape',
        bubbles: true,
        cancelable: true,
      });
      act(() => {
        input.dispatchEvent(escapeEvent);
      });

      expect(escapeEvent.defaultPrevented).toBe(true);
      expect(onWindowEscape).not.toHaveBeenCalled();
      expect(onChange).not.toHaveBeenCalled();
      expect(screen.getByRole('button', { name: 'Ctrl + Space' })).toBeDefined();
    } finally {
      window.removeEventListener('keydown', handleWindowKeyDown);
    }
  });
});
