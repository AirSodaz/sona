import { act, renderHook } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { useAuxWindowState } from '../useAuxWindowState';

const mocks = vi.hoisted(() => ({
  get: vi.fn(),
  listen: vi.fn(),
  windowListen: vi.fn(),
}));

vi.mock('../../services/auxWindowStateService', () => ({
  auxWindowStateService: { get: mocks.get },
}));
vi.mock('../../services/tauri/platform/events', () => ({ listen: mocks.listen }));
vi.mock('../../services/tauri/platform/windows', () => ({
  getCurrentWebviewWindow: () => ({ listen: mocks.windowListen }),
}));

afterEach(() => {
  vi.useRealTimers();
  vi.resetAllMocks();
});

describe('useAuxWindowState', () => {
  it('applies the initial revision zero and ignores repeated or older states', async () => {
    vi.useFakeTimers();
    const initial = { revision: 0, value: 'remote' };
    mocks.get.mockResolvedValue(initial);
    let onEvent!: (event: { payload: typeof initial }) => void;
    mocks.listen.mockImplementation(async (_event, callback) => {
      onEvent = callback;
      return vi.fn();
    });
    mocks.windowListen.mockResolvedValue(vi.fn());
    const onStateApplied = vi.fn();

    const { result, unmount } = renderHook(() =>
      useAuxWindowState({
        label: 'caption',
        eventName: 'state',
        defaultState: { revision: 0, value: 'default' },
        onStateApplied,
      })
    );
    await act(async () => {});
    expect(result.current).toEqual(initial);
    expect(onStateApplied).toHaveBeenCalledTimes(1);

    await act(async () => {
      onEvent({ payload: { ...initial } });
      await vi.advanceTimersByTimeAsync(360);
    });
    expect(onStateApplied).toHaveBeenCalledTimes(1);

    await act(async () => {
      onEvent({ payload: { revision: 2, value: 'new' } });
      onEvent({ payload: { revision: 1, value: 'old' } });
      await vi.advanceTimersByTimeAsync(120);
    });
    expect(result.current).toEqual({ revision: 2, value: 'new' });
    expect(onStateApplied).toHaveBeenCalledTimes(2);

    mocks.get.mockResolvedValue({ revision: 3, value: 'recovered by polling' });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(120);
    });
    expect(result.current).toEqual({ revision: 3, value: 'recovered by polling' });
    expect(onStateApplied).toHaveBeenCalledTimes(3);
    unmount();
  });

  it('does not start polling when setup finishes after unmount', async () => {
    vi.useFakeTimers();
    let resolveSnapshot!: (value: null) => void;
    mocks.get.mockReturnValue(
      new Promise((resolve) => {
        resolveSnapshot = resolve;
      })
    );
    mocks.listen.mockResolvedValue(vi.fn());
    mocks.windowListen.mockResolvedValue(vi.fn());

    const { unmount } = renderHook(() =>
      useAuxWindowState({ label: 'caption', eventName: 'state', defaultState: { revision: 0 } })
    );
    unmount();
    await act(async () => {
      resolveSnapshot(null);
    });

    expect(vi.getTimerCount()).toBe(0);
    expect(mocks.get).toHaveBeenCalledTimes(1);
  });
});
