import { useEffect, useState } from 'react';

function shouldSkipExitAnimation(): boolean {
  if (typeof window === 'undefined') {
    return true;
  }
  if (window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches) {
    return true;
  }
  // Skip exit delay in non-animation environments (e.g. jsdom unit tests)
  if (typeof Element === 'undefined' || typeof Element.prototype.getAnimations !== 'function') {
    return true;
  }
  return false;
}

export interface AnimatedPresenceState {
  isRendered: boolean;
  isClosing: boolean;
}

export function useAnimatedPresence(isOpen: boolean, exitDurationMs = 130): AnimatedPresenceState {
  const [prevOpen, setPrevOpen] = useState(isOpen);
  const [isExiting, setIsExiting] = useState(false);

  if (prevOpen !== isOpen) {
    setPrevOpen(isOpen);
    if (isOpen) {
      setIsExiting(false);
    } else if (!shouldSkipExitAnimation()) {
      setIsExiting(true);
    } else {
      setIsExiting(false);
    }
  }

  useEffect(() => {
    if (!isExiting) {
      return undefined;
    }
    const timer = window.setTimeout(() => {
      setIsExiting(false);
    }, exitDurationMs);
    return () => window.clearTimeout(timer);
  }, [isExiting, exitDurationMs]);

  return {
    isRendered: isOpen || isExiting,
    isClosing: !isOpen && isExiting,
  };
}
