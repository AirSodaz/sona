import { act, renderHook, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { useAppUpdaterStore } from '../../stores/appUpdaterStore';
import { useDialogStore } from '../../stores/dialogStore';
import { useOnboardingStore } from '../../stores/onboardingStore';
import { useTranscriptStore as useRealTranscriptStore } from '../../stores/transcriptStore';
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
      recordingSessionId: null,
      activeSessionId: 'default',
      createBatchAdhocSessionId: null,
    });
    useRealTranscriptStore.getState().setIsAgentRecording(false);
    useOnboardingStore.setState({ isOpen: false });
    useDialogStore.setState({
      isOpen: false,
      options: null,
      resolveRef: null,
      checkboxResolveRef: null,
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
        macosAppMenu: {
          fileMenuTitle: 'menu.file',
          editMenuTitle: 'menu.edit',
          viewMenuTitle: 'menu.view',
          windowMenuTitle: 'menu.window',
          helpMenuTitle: 'menu.help',
          aboutText: 'menu.about',
          updatesText: 'menu.check_updates',
          settingsText: 'menu.settings',
          servicesText: 'menu.services',
          hideText: 'menu.hide',
          hideOthersText: 'menu.hide_others',
          showAllText: 'menu.show_all',
          quitText: 'menu.quit',
          newText: 'menu.new_recording',
          importText: 'menu.import_media',
          closeWindowText: 'menu.close_window',
          undoText: 'menu.undo',
          redoText: 'menu.redo',
          cutText: 'common.cut',
          copyText: 'common.copy',
          pasteText: 'common.paste',
          selectAllText: 'common.select_all',
          modeCreateText: 'panel.create',
          modeProjectsText: 'panel.projects',
          modeToolsText: 'panel.tools',
          captionText: 'tray.live_caption',
          fullscreenText: 'menu.fullscreen',
          activeMode: 'projects',
          minimizeText: 'menu.minimize',
          zoomText: 'menu.zoom',
          bringAllToFrontText: 'menu.bring_all_to_front',
          githubText: 'menu.github',
          openLogsText: 'settings.about_open_logs',
          noticesText: 'menu.notices',
        },
      });
    });
  });

  it('syncs macosAppMenu.updatesText with restart-to-update when downloaded on macOS', async () => {
    isMacPlatformMock.mockReturnValue(true);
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
          macosAppMenu: expect.objectContaining({
            updatesText: 'tray.restart_to_update',
          }),
        })
      );
    });
  });

  it('handles menu-file-new with confirmation for non-empty drafts and guards active recordings', async () => {
    const confirmSpy = vi.spyOn(useDialogStore.getState(), 'confirm').mockResolvedValue(false);
    useTranscriptStore.setState({
      mode: 'tools',
      ingestionFocus: 'batch',
      isRecording: false,
      recordingSessionId: null,
      activeSessionId: 'default',
      segments: [{ id: 'seg-1', start: 0, end: 1, text: 'Draft line', isFinal: true }],
      title: 'Draft Title',
    });
    useRealTranscriptStore.getState().setIsAgentRecording(false);

    renderHook(() => useTrayHandling(vi.fn(), vi.fn()));
    await waitFor(() => {
      expect(listeners.has('menu-file-new')).toBe(true);
    });

    // Cancelling confirmation preserves the draft.
    confirmSpy.mockResolvedValueOnce(false);
    await act(async () => {
      await listeners.get('menu-file-new')?.();
    });
    expect(confirmSpy).toHaveBeenCalledWith('menu.new_recording_confirm_message', {
      title: 'menu.new_recording_confirm_title',
      variant: 'warning',
      confirmLabel: 'menu.new_recording_confirm_action',
    });
    expect(useTranscriptStore.getState().mode).toBe('create');
    expect(useTranscriptStore.getState().ingestionFocus).toBe('live');
    expect(useTranscriptStore.getState().segments).toHaveLength(1);
    expect(useTranscriptStore.getState().title).toBe('Draft Title');

    // Confirming clears segments and title.
    confirmSpy.mockResolvedValueOnce(true);
    await act(async () => {
      await listeners.get('menu-file-new')?.();
    });
    expect(useTranscriptStore.getState().segments).toEqual([]);
    expect(useTranscriptStore.getState().title).toBe('');

    // Agent recording skips confirmation and preserves segments.
    confirmSpy.mockClear();
    useTranscriptStore.setState({
      mode: 'projects',
      ingestionFocus: 'batch',
      isRecording: false,
      recordingSessionId: null,
      segments: [{ id: 'seg-2', start: 0, end: 1, text: 'Agent line', isFinal: true }],
    });
    useRealTranscriptStore.getState().setIsAgentRecording(true);
    await act(async () => {
      await listeners.get('menu-file-new')?.();
    });
    expect(useTranscriptStore.getState().mode).toBe('create');
    expect(useTranscriptStore.getState().ingestionFocus).toBe('live');
    expect(confirmSpy).not.toHaveBeenCalled();
    expect(useTranscriptStore.getState().segments).toEqual([
      { id: 'seg-2', start: 0, end: 1, text: 'Agent line', isFinal: true },
    ]);

    // Stale recordingSessionId skips confirmation and preserves segments.
    useRealTranscriptStore.getState().setIsAgentRecording(false);
    useTranscriptStore.setState({
      mode: 'tools',
      ingestionFocus: 'batch',
      isRecording: false,
      recordingSessionId: 'default',
    });
    await act(async () => {
      await listeners.get('menu-file-new')?.();
    });
    expect(confirmSpy).not.toHaveBeenCalled();
    expect(useTranscriptStore.getState().segments).toEqual([
      { id: 'seg-2', start: 0, end: 1, text: 'Agent line', isFinal: true },
    ]);
    // Blocked when a blocking dialog is already open (e.g. pressing Cmd+N again during confirm).
    confirmSpy.mockClear();
    useDialogStore.setState({
      isOpen: true,
      options: { message: 'Confirm?', type: 'confirm' },
      resolveRef: vi.fn(),
      checkboxResolveRef: null,
    });
    await act(async () => {
      await listeners.get('menu-file-new')?.();
    });
    expect(confirmSpy).not.toHaveBeenCalled();
    useDialogStore.setState({
      isOpen: false,
      options: null,
      resolveRef: null,
      checkboxResolveRef: null,
    });

    // If a recording starts on another session while confirmation is pending, do not clear.
    let resolveConfirm!: (value: boolean) => void;
    confirmSpy.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveConfirm = resolve;
        })
    );
    useTranscriptStore.setState({
      mode: 'create',
      ingestionFocus: 'live',
      isRecording: false,
      recordingSessionId: null,
      segments: [{ id: 'seg-3', start: 0, end: 1, text: 'Keep me', isFinal: true }],
    });
    await act(async () => {
      const pending = listeners.get('menu-file-new')?.();
      useTranscriptStore.setState({ recordingSessionId: 'other-session' });
      resolveConfirm(true);
      await pending;
    });
    expect(useTranscriptStore.getState().segments).toEqual([
      { id: 'seg-3', start: 0, end: 1, text: 'Keep me', isFinal: true },
    ]);
    confirmSpy.mockRestore();
  });

  it('handles menu-file-import by switching to batch mode and requesting the picker', async () => {
    const pickerSpy = vi.fn();
    window.addEventListener('sona:request-batch-import-picker', pickerSpy);
    useTranscriptStore.setState({ mode: 'tools', ingestionFocus: 'live' });

    renderHook(() => useTrayHandling(vi.fn(), vi.fn()));
    await waitFor(() => {
      expect(listeners.has('menu-file-import')).toBe(true);
    });

    // Blocked while onboarding is open.
    useOnboardingStore.setState({ isOpen: true });
    await act(async () => {
      await listeners.get('menu-file-import')?.();
    });
    expect(pickerSpy).not.toHaveBeenCalled();
    expect(useTranscriptStore.getState().mode).toBe('tools');

    // Blocked while settings overlay is mounted.
    useOnboardingStore.setState({ isOpen: false });
    const overlay = document.createElement('div');
    overlay.className = 'settings-overlay';
    document.body.appendChild(overlay);
    await act(async () => {
      await listeners.get('menu-file-import')?.();
    });
    expect(pickerSpy).not.toHaveBeenCalled();
    overlay.remove();

    await act(async () => {
      await listeners.get('menu-file-import')?.();
    });

    expect(useTranscriptStore.getState().mode).toBe('create');
    expect(useTranscriptStore.getState().ingestionFocus).toBe('batch');
    expect(pickerSpy).toHaveBeenCalledTimes(1);
    window.removeEventListener('sona:request-batch-import-picker', pickerSpy);
  });

  it('handles menu-view-mode, blurs contentEditable, respects overlays, and ignores invalid payloads', async () => {
    renderHook(() => useTrayHandling(vi.fn(), vi.fn()));
    await waitFor(() => {
      expect(listeners.has('menu-view-mode')).toBe(true);
    });

    // Blocked when a blocking dialog is active.
    useDialogStore.setState({
      isOpen: true,
      options: { message: 'Wait', type: 'alert' },
      resolveRef: vi.fn(),
      checkboxResolveRef: null,
    });
    await act(async () => {
      await listeners.get('menu-view-mode')?.({ payload: 'tools' });
    });
    expect(useTranscriptStore.getState().mode).toBe('create');
    useDialogStore.setState({
      isOpen: false,
      options: null,
      resolveRef: null,
      checkboxResolveRef: null,
    });

    const editable = document.createElement('div');
    editable.tabIndex = 0;
    editable.contentEditable = 'true';
    Object.defineProperty(editable, 'isContentEditable', { value: true });
    const blurSpy = vi.spyOn(editable, 'blur');
    document.body.appendChild(editable);
    editable.focus();

    await act(async () => {
      await listeners.get('menu-view-mode')?.({ payload: 'tools' });
    });
    expect(blurSpy).toHaveBeenCalledTimes(1);
    expect(useTranscriptStore.getState().mode).toBe('tools');
    editable.remove();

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
