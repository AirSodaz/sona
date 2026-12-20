import { useEffect } from 'react';
import { APP_FONT_STACKS, normalizeAppFont } from '../constants/appFonts';
import { useUIConfig } from '../stores/configStore';

export function useFontEffect() {
  const { font } = useUIConfig();

  useEffect(() => {
    const currentFont = normalizeAppFont(font);
    const root = document.documentElement;

    // Monospace tokens always remain monospace regardless of UI/body font selection.
    root.style.removeProperty('--font-mono');

    if (currentFont === 'system') {
      root.style.removeProperty('--font-sans');
      root.style.removeProperty('--font-serif');
      return;
    }

    const fontFamily = APP_FONT_STACKS[currentFont];
    root.style.setProperty('--font-sans', fontFamily);
    root.style.setProperty('--font-serif', fontFamily);
  }, [font]);
}
