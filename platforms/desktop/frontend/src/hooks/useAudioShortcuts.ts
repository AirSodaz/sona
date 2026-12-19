import { type RefObject, useEffect } from 'react';
import { logger } from '../utils/logger';

interface AudioShortcutsProps {
  audioRef: RefObject<HTMLAudioElement | null>;
  seekTo: (time: number) => void;
  setIsPlaying: (isPlaying: boolean) => void;
  volume: number;
  setVolume: (volume: number) => void;
  toggleMute: () => void;
  enabled?: boolean;
}

function isMacPlatform(): boolean {
  return typeof navigator !== 'undefined' && /Mac|iPhone|iPad|iPod/i.test(navigator.platform);
}

function clampForwardSeek(audio: HTMLAudioElement, deltaSeconds: number): number {
  const nextTime = audio.currentTime + deltaSeconds;
  return Number.isFinite(audio.duration) && audio.duration > 0
    ? Math.min(audio.duration, nextTime)
    : nextTime;
}

/**
 * Hook to handle keyboard shortcuts for audio playback.
 *
 * Supported keys outside text inputs:
 * - Space/K: Play/Pause
 * - ArrowLeft/Right: Seek -/+ 5s
 * - ArrowUp/Down: Volume +/- 10%
 * - M: Mute toggle
 *
 * Supported Alt-modified keys while editing segments:
 * - Alt+K: Play/Pause
 * - Alt+ArrowLeft/Right (Ctrl+Alt+ArrowLeft/Right on macOS to preserve Option word navigation): Seek -/+ 3s
 *
 * @param props - Dependencies required for shortcut handling.
 */
export function useAudioShortcuts({
  audioRef,
  seekTo,
  setIsPlaying,
  volume,
  setVolume,
  toggleMute,
  enabled = true,
}: AudioShortcutsProps) {
  useEffect(() => {
    if (!enabled) {
      return;
    }

    const togglePlayPause = (audio: HTMLAudioElement) => {
      if (audio.paused) {
        audio.play().catch(logger.error);
        setIsPlaying(true);
      } else {
        audio.pause();
        setIsPlaying(false);
      }
    };

    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.isComposing) return;
      const audio = audioRef.current;
      if (!audio) return;

      const target = e.target as HTMLElement | null;
      const isTextTarget = Boolean(
        target &&
          (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable)
      );

      if (isTextTarget) {
        const isSegmentEditorTarget = Boolean(
          target &&
            (target.closest('.segment-input') ||
              target.classList.contains('segment-translation-input'))
        );
        if (!isSegmentEditorTarget || !e.altKey || e.metaKey || e.shiftKey) {
          return;
        }
        if (!e.ctrlKey && (e.code === 'KeyK' || e.key.toLowerCase() === 'k')) {
          e.preventDefault();
          togglePlayPause(audio);
          return;
        }
        // Preserve native Option+Arrow word navigation on macOS by requiring Ctrl+Alt there.
        const allowsSeekArrows = isMacPlatform() ? e.ctrlKey : !e.ctrlKey;
        if (!allowsSeekArrows) {
          return;
        }
        if (e.key === 'ArrowLeft') {
          e.preventDefault();
          seekTo(Math.max(0, audio.currentTime - 3));
          return;
        }
        if (e.key === 'ArrowRight') {
          e.preventDefault();
          seekTo(clampForwardSeek(audio, 3));
          return;
        }
        return;
      }

      if (e.ctrlKey || e.metaKey || e.altKey) {
        return;
      }

      switch (e.key) {
        case ' ':
        case 'k': // YouTube style pause
          e.preventDefault();
          togglePlayPause(audio);
          break;
        case 'ArrowLeft':
          e.preventDefault();
          seekTo(Math.max(0, audio.currentTime - 5));
          break;
        case 'ArrowRight':
          e.preventDefault();
          seekTo(clampForwardSeek(audio, 5));
          break;
        case 'ArrowUp':
          e.preventDefault();
          setVolume(volume + 0.1);
          break;
        case 'ArrowDown':
          e.preventDefault();
          setVolume(volume - 0.1);
          break;
        case 'm':
          toggleMute();
          break;
      }
    };

    window.addEventListener('keydown', handleKeyDown);
    return () => {
      window.removeEventListener('keydown', handleKeyDown);
    };
  }, [audioRef, seekTo, setIsPlaying, volume, setVolume, toggleMute, enabled]);
}
