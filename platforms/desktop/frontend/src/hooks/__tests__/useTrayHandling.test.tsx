import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { useAppUpdaterStore } from '../../stores/appUpdaterStore';
import { useTranscriptStore } from '../../test-utils/transcriptStoreTestUtils';
import { useTrayHandling } from '../useTrayHandling';

const invokeMock = vi.fn();
const listenMock = vi.fn();
const forceExitWithGuardMock = vi.fn();
const listeners = new Map<string, (...args: unknown[]) => unknown>();

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: (...args: unknown[]) => listenMock(...args),
}));

vi.mock('../../services/quitGuard', () => ({
  forceExitWithGuard: (...args: unknown[]) => forceExitWithGuardMock(...args),
}));

const isMacPlatformMock = vi.fn(() => false);
vi.mock('../../utils/platform', () => ({
  isMacPlatform: () => isMacPlatformMock(),
}));

const stopActiveRecordingMock = vi.fn().mockResolvedValue(true);
vi.mock('../../stores/transcriptCoordinator', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../stores/transcriptCoordinator')>();
  return {
    ...actual,
    stopActiveRecording: () => stopActiveRecordingMock(),
  };
});
vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, string>) =>
      opts?.status ? `${key}:${opts.status}` : key,
    i18n: {
      language: 'en',
    },
  }),
  initReactI18next: {
    type: '3rdParty',
    init: () => undefined,
  },
}));

describe('useTrayHandling', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    isMacPlatformMock.mockReturnValue(false);
    listeners.clear();
    useTranscriptStore.setState({
      isCaptionMode: false,
      mode: 'create',
      ingestionFocus: 'live',
      isRecording: false,
      activeSessionId: 'default',
      createBatchAdhocSessionId: null,
    });
    useAppUpdaterStore.setState({
      status: 'idle',
      updateInfo: null,
    });
    invokeMock.mockResolvedValue(undefined);
    forceExitWithGuardMock.mockResolvedValue(true);
    listenMock.mockImplementation(
      async (eventName: string, callback: (...args: unknown[]) => unknown) => {
        listeners.set(eventName, callback);
        return vi.fn();
      }
    );
  });

  it('routes request-quit through the shared quit guard', async () => {
    renderHook(() => useTrayHandling(vi.fn(), vi.fn()));

    await waitFor(() => {
      expect(listeners.has('request-quit')).toBe(true);
    });

    await act(async () => {
      await listeners.get('request-quit')?.();
    });

    expect(forceExitWithGuardMock).toHaveBeenCalledTimes(1);
  });

  it('calls stopActiveRecording when tray-stop-recording event is received', async () => {
    renderHook(() => useTrayHandling(vi.fn(), vi.fn()));

    await waitFor(() => {
      expect(listeners.has('tray-stop-recording')).toBe(true);
    });

    await act(async () => {
      await listeners.get('tray-stop-recording')?.();
    });

    expect(stopActiveRecordingMock).toHaveBeenCalledTimes(1);
  });

  it('does not re-register listeners on rerender with new callback references', async () => {
    const setIsSettingsOpen1 = vi.fn();
    const setSettingsInitialTab1 = vi.fn();
    const { rerender } = renderHook(({ setOpen, setTab }) => useTrayHandling(setOpen, setTab), {
      initialProps: {
        setOpen: setIsSettingsOpen1,
        setTab: setSettingsInitialTab1,
      },
    });

    await waitFor(() => {
      expect(listeners.has('open-settings')).toBe(true);
    });
    const initialListenCallCount = listenMock.mock.calls.length;

    const setIsSettingsOpen2 = vi.fn();
    const setSettingsInitialTab2 = vi.fn();
    rerender({
      setOpen: setIsSettingsOpen2,
      setTab: setSettingsInitialTab2,
    });

    // Listener count should remain unchanged (no re-registration)
    expect(listenMock.mock.calls.length).toBe(initialListenCallCount);

    // Firing event uses the updated callback references
    await act(async () => {
      await listeners.get('open-settings')?.();
    });

    expect(setIsSettingsOpen1).not.toHaveBeenCalled();
    expect(setSettingsInitialTab1).not.toHaveBeenCalled();
    expect(setIsSettingsOpen2).toHaveBeenCalledWith(true);
    expect(setSettingsInitialTab2).toHaveBeenCalledWith('general');
  });

  it('syncs tray menu texts and caption checked state via update_tray_menu', async () => {
    renderHook(() => useTrayHandling(vi.fn(), vi.fn()));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith('update_tray_menu', {
        showText: 'tray.show',
        settingsText: 'tray.settings',
        updatesText: 'tray.check_updates',
        quitText: 'tray.quit',
        captionText: 'tray.live_caption',
        captionChecked: false,
        disconnectAgentText: 'tray.disconnect_agent',
        stopRecordingText: 'tray.stop_recording',
        statusLabelText: 'tray.status_label:{{status}}',
        statusIdleText: 'tray.status_idle',
        statusRecordingText: 'tray.status_recording',
        statusAgentConnectedText: 'tray.status_agent_connected',
      });
    });

    await act(async () => {
      await listeners.get('toggle-caption')?.();
    });

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        'update_tray_menu',
        expect.objectContaining({
          captionChecked: true,
        })
      );
    });
  });

  it('shows restart-to-update tray label and triggers relaunch when update is downloaded', async () => {
    const relaunchSpy = vi
      .spyOn(useAppUpdaterStore.getState(), 'relaunchToUpdate')
      .mockResolvedValue(undefined);
    useAppUpdaterStore.setState({
      status: 'downloaded',
      updateInfo: {
        version: '2.3.4',
        currentVersion: '2.3.3',
        date: null,
        body: null,
      },
    });

    renderHook(() => useTrayHandling(vi.fn(), vi.fn()));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        'update_tray_menu',
        expect.objectContaining({
          updatesText: 'tray.restart_to_update',
        })
      );
    });

    await act(async () => {
      await listeners.get('check-updates')?.();
    });

    expect(relaunchSpy).toHaveBeenCalledTimes(1);
    relaunchSpy.mockRestore();
  });

  it('sends localized macosAppMenu payload with activeMode on macOS', async () => {
    isMacPlatformMock.mockReturnValue(true);
    useTranscriptStore.setState({ mode: 'projects' });

    renderHook(() => useTrayHandling(vi.fn(), vi.fn()));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        'update_tray_menu',
        expect.objectContaining({
          macosAppMenu: expect.objectContaining({
            fileMenuTitle: 'menu.file',
            editMenuTitle: 'menu.edit',
            viewMenuTitle: 'menu.view',
            windowMenuTitle: 'menu.window',
            helpMenuTitle: 'menu.help',
            settingsText: 'menu.settings',
            quitText: 'menu.quit',
            activeMode: 'projects',
            modeCreateText: 'panel.create',
            modeProjectsText: 'panel.projects',
            modeToolsText: 'panel.tools',
            captionText: 'tray.live_caption',
            openLogsText: 'settings.about_open_logs',
            noticesText: 'settings.about_built_with',
          }),
        })
      );
    });
  });

  it('handles menu-file-new by clearing draft only when not recording', async () => {
    useTranscriptStore.setState({
      mode: 'tools',
      ingestionFocus: 'batch',
      isRecording: false,
      activeSessionId: 'default',
      segments: [{ id: 'seg-1', start: 0, end: 1, text: 'Draft line', isFinal: true }],
      title: 'Draft Title',
    });

    renderHook(() => useTrayHandling(vi.fn(), vi.fn()));
    await waitFor(() => {
      expect(listeners.has('menu-file-new')).toBe(true);
    });

    await act(async () => {
      await listeners.get('menu-file-new')?.();
    });

    expect(useTranscriptStore.getState().mode).toBe('create');
    expect(useTranscriptStore.getState().ingestionFocus).toBe('live');
    expect(useTranscriptStore.getState().segments).toEqual([]);
    expect(useTranscriptStore.getState().title).toBe('');

    useTranscriptStore.setState({
      mode: 'projects',
      ingestionFocus: 'batch',
      isRecording: true,
      activeSessionId: 'default',
      segments: [{ id: 'seg-2', start: 0, end: 1, text: 'Live line', isFinal: true }],
    });

    await act(async () => {
      await listeners.get('menu-file-new')?.();
    });

    expect(useTranscriptStore.getState().mode).toBe('create');
    expect(useTranscriptStore.getState().ingestionFocus).toBe('live');
    expect(useTranscriptStore.getState().segments).toEqual([
      { id: 'seg-2', start: 0, end: 1, text: 'Live line', isFinal: true },
    ]);
  });

  it('handles menu-file-import by switching to batch mode and requesting the picker', async () => {
    const pickerSpy = vi.fn();
    window.addEventListener('sona:request-batch-import-picker', pickerSpy);
    useTranscriptStore.setState({ mode: 'tools', ingestionFocus: 'live' });

    renderHook(() => useTrayHandling(vi.fn(), vi.fn()));
    await waitFor(() => {
      expect(listeners.has('menu-file-import')).toBe(true);
    });

    await act(async () => {
      await listeners.get('menu-file-import')?.();
    });

    expect(useTranscriptStore.getState().mode).toBe('create');
    expect(useTranscriptStore.getState().ingestionFocus).toBe('batch');
    expect(pickerSpy).toHaveBeenCalledTimes(1);
    window.removeEventListener('sona:request-batch-import-picker', pickerSpy);
  });

  it('handles menu-view-mode and ignores invalid payloads', async () => {
    renderHook(() => useTrayHandling(vi.fn(), vi.fn()));
    await waitFor(() => {
      expect(listeners.has('menu-view-mode')).toBe(true);
    });

    await act(async () => {
      await listeners.get('menu-view-mode')?.({ payload: 'tools' });
    });
    expect(useTranscriptStore.getState().mode).toBe('tools');

    await act(async () => {
      await listeners.get('menu-view-mode')?.({ payload: 'unknown' });
    });
    expect(useTranscriptStore.getState().mode).toBe('tools');

    await act(async () => {
      await listeners.get('menu-view-mode')?.({ payload: 'projects' });
    });
    expect(useTranscriptStore.getState().mode).toBe('projects');
  });
});
