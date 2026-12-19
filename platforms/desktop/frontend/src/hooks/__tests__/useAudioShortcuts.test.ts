import { renderHook } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { useAudioShortcuts } from '../useAudioShortcuts';

describe('useAudioShortcuts', () => {
  function setup() {
    const audio = {
      paused: true,
      currentTime: 10,
      duration: 60,
      play: vi.fn().mockResolvedValue(undefined),
      pause: vi.fn(),
    } as unknown as HTMLAudioElement;
    const seekTo = vi.fn();
    const setIsPlaying = vi.fn();
    const setVolume = vi.fn();
    const toggleMute = vi.fn();

    renderHook(() =>
      useAudioShortcuts({
        audioRef: { current: audio },
        seekTo,
        setIsPlaying,
        volume: 0.8,
        setVolume,
        toggleMute,
      })
    );

    return { audio, seekTo, setIsPlaying, setVolume, toggleMute };
  }

  it('ignores plain playback keys inside segment-input while allowing Alt+K and Alt+Arrows', () => {
    const { audio, seekTo, setIsPlaying } = setup();
    const editable = document.createElement('div');
    editable.className = 'segment-input';
    editable.contentEditable = 'true';
    Object.defineProperty(editable, 'isContentEditable', { configurable: true, value: true });
    document.body.appendChild(editable);

    editable.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', bubbles: true }));
    editable.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', bubbles: true }));
    editable.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true }));
    editable.dispatchEvent(
      new KeyboardEvent('keydown', {
        key: 'ArrowLeft',
        altKey: true,
        shiftKey: true,
        bubbles: true,
      })
    );
    expect(audio.play).not.toHaveBeenCalled();
    expect(seekTo).not.toHaveBeenCalled();

    editable.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'k', code: 'KeyK', altKey: true, bubbles: true })
    );
    expect(audio.play).toHaveBeenCalledOnce();
    expect(setIsPlaying).toHaveBeenCalledWith(true);

    editable.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'ArrowLeft', altKey: true, bubbles: true })
    );
    expect(seekTo).toHaveBeenLastCalledWith(7);

    editable.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'ArrowRight', altKey: true, bubbles: true })
    );
    expect(seekTo).toHaveBeenLastCalledWith(13);

    document.body.removeChild(editable);
  });

  it('ignores regular shortcuts when Ctrl/Cmd/Alt modifiers are held outside inputs', () => {
    const { audio, toggleMute } = setup();

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true }));
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'm', metaKey: true }));

    expect(audio.play).not.toHaveBeenCalled();
    expect(toggleMute).not.toHaveBeenCalled();
  });

  it('ignores IME composing keydowns and avoids clamping forward seek to 0 when duration is unavailable', () => {
    const audio = {
      paused: true,
      currentTime: 10,
      duration: Number.NaN,
      play: vi.fn().mockResolvedValue(undefined),
      pause: vi.fn(),
    } as unknown as HTMLAudioElement;
    const seekTo = vi.fn();
    const setIsPlaying = vi.fn();

    renderHook(() =>
      useAudioShortcuts({
        audioRef: { current: audio },
        seekTo,
        setIsPlaying,
        volume: 0.8,
        setVolume: vi.fn(),
        toggleMute: vi.fn(),
      })
    );

    window.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', isComposing: true }));
    expect(audio.play).not.toHaveBeenCalled();

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight' }));
    expect(seekTo).toHaveBeenLastCalledWith(15);
  });

  it('preserves Option+Arrow word navigation on macOS while supporting Ctrl+Alt+Arrows and Alt+K', () => {
    const originalPlatform = navigator.platform;
    Object.defineProperty(navigator, 'platform', {
      configurable: true,
      value: 'MacIntel',
    });

    try {
      const { audio, seekTo } = setup();
      const editable = document.createElement('div');
      editable.className = 'segment-input';
      editable.contentEditable = 'true';
      Object.defineProperty(editable, 'isContentEditable', { configurable: true, value: true });
      document.body.appendChild(editable);

      const optionLeft = new KeyboardEvent('keydown', {
        key: 'ArrowLeft',
        altKey: true,
        bubbles: true,
        cancelable: true,
      });
      editable.dispatchEvent(optionLeft);
      expect(seekTo).not.toHaveBeenCalled();
      expect(optionLeft.defaultPrevented).toBe(false);

      editable.dispatchEvent(
        new KeyboardEvent('keydown', {
          key: 'ArrowLeft',
          altKey: true,
          ctrlKey: true,
          bubbles: true,
        })
      );
      expect(seekTo).toHaveBeenLastCalledWith(7);

      editable.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'k', code: 'KeyK', altKey: true, bubbles: true })
      );
      expect(audio.play).toHaveBeenCalledOnce();

      document.body.removeChild(editable);
    } finally {
      Object.defineProperty(navigator, 'platform', {
        configurable: true,
        value: originalPlatform,
      });
    }
  });

  it('ignores Alt+K and Alt+Arrows inside non-segment contenteditable elements', () => {
    const { audio, seekTo } = setup();
    const editable = document.createElement('div');
    editable.contentEditable = 'true';
    Object.defineProperty(editable, 'isContentEditable', { configurable: true, value: true });
    document.body.appendChild(editable);

    editable.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'k', code: 'KeyK', altKey: true, bubbles: true })
    );
    editable.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'ArrowLeft', altKey: true, bubbles: true })
    );
    expect(audio.play).not.toHaveBeenCalled();
    expect(seekTo).not.toHaveBeenCalled();

    document.body.removeChild(editable);
  });
});
