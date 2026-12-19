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
 * - Alt+ArrowLeft/Right: Seek -/+ 3s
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
            (target.isContentEditable || target.classList.contains('segment-translation-input'))
        );
        if (!isSegmentEditorTarget || !e.altKey || e.ctrlKey || e.metaKey) {
          return;
        }
        if (e.code === 'KeyK' || e.key.toLowerCase() === 'k') {
          e.preventDefault();
          togglePlayPause(audio);
          return;
        }
        if (e.key === 'ArrowLeft') {
          e.preventDefault();
          seekTo(Math.max(0, audio.currentTime - 3));
          return;
        }
        if (e.key === 'ArrowRight') {
          e.preventDefault();
          seekTo(Math.min(audio.duration || 0, audio.currentTime + 3));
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
          seekTo(Math.min(audio.duration || 0, audio.currentTime + 5));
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
