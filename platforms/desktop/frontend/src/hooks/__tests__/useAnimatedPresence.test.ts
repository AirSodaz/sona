import { act, renderHook } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { useAnimatedPresence } from '../useAnimatedPresence';

function mockMatchMedia(reduced: boolean): void {
  Object.defineProperty(window, 'matchMedia', {
    writable: true,
    configurable: true,
    value: vi.fn().mockImplementation((query: string) => ({
      matches: query.includes('prefers-reduced-motion') ? reduced : false,
      media: query,
      onchange: null,
      addListener: vi.fn(),
      removeListener: vi.fn(),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      dispatchEvent: vi.fn(),
    })),
  });
}

describe('useAnimatedPresence', () => {
  const originalGetAnimations = Element.prototype.getAnimations;
  const originalMatchMedia = window.matchMedia;

  afterEach(() => {
    vi.useRealTimers();
    if (originalGetAnimations) {
      Element.prototype.getAnimations = originalGetAnimations;
    } else {
      delete (Element.prototype as { getAnimations?: unknown }).getAnimations;
    }
    Object.defineProperty(window, 'matchMedia', {
      writable: true,
      configurable: true,
      value: originalMatchMedia,
    });
  });

  it('tracks open and immediate unmount when getAnimations is unavailable', () => {
    delete (Element.prototype as { getAnimations?: unknown }).getAnimations;
    mockMatchMedia(false);

    const { result, rerender } = renderHook(({ isOpen }) => useAnimatedPresence(isOpen, 130), {
      initialProps: { isOpen: false },
    });

    expect(result.current).toEqual({ isRendered: false, isClosing: false });

    rerender({ isOpen: true });
    expect(result.current).toEqual({ isRendered: true, isClosing: false });

    rerender({ isOpen: false });
    expect(result.current).toEqual({ isRendered: false, isClosing: false });
  });

  it('delays unmount and sets isClosing when Web Animations are supported', () => {
    vi.useFakeTimers();
    Element.prototype.getAnimations = vi.fn(() => []);
    mockMatchMedia(false);

    const { result, rerender } = renderHook(({ isOpen }) => useAnimatedPresence(isOpen, 130), {
      initialProps: { isOpen: true },
    });

    expect(result.current).toEqual({ isRendered: true, isClosing: false });

    rerender({ isOpen: false });
    expect(result.current).toEqual({ isRendered: true, isClosing: true });

    act(() => {
      vi.advanceTimersByTime(129);
    });
    expect(result.current).toEqual({ isRendered: true, isClosing: true });

    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(result.current).toEqual({ isRendered: false, isClosing: false });
  });

  it('unmounts immediately when prefers-reduced-motion is enabled', () => {
    vi.useFakeTimers();
    Element.prototype.getAnimations = vi.fn(() => []);
    mockMatchMedia(true);

    const { result, rerender } = renderHook(({ isOpen }) => useAnimatedPresence(isOpen, 130), {
      initialProps: { isOpen: true },
    });

    rerender({ isOpen: false });
    expect(result.current).toEqual({ isRendered: false, isClosing: false });
  });

  it('cancels exit timer if reopened before exit completes', () => {
    vi.useFakeTimers();
    Element.prototype.getAnimations = vi.fn(() => []);
    mockMatchMedia(false);

    const { result, rerender } = renderHook(({ isOpen }) => useAnimatedPresence(isOpen, 130), {
      initialProps: { isOpen: true },
    });

    rerender({ isOpen: false });
    expect(result.current).toEqual({ isRendered: true, isClosing: true });

    act(() => {
      vi.advanceTimersByTime(60);
    });

    rerender({ isOpen: true });
    expect(result.current).toEqual({ isRendered: true, isClosing: false });

    act(() => {
      vi.advanceTimersByTime(200);
    });
    expect(result.current).toEqual({ isRendered: true, isClosing: false });
  });
});
