import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type * as RecognizerModule from '../../services/tauri/recognizer';
import { useAppUpdaterStore } from '../../stores/appUpdaterStore';
import { useModelDownloadStore } from '../../stores/modelDownloadStore';
import { useNotificationPanelStore } from '../../stores/notificationPanelStore';
import { useSpeakerNotificationStore } from '../../stores/speakerNotificationStore';
import type { TaskLedgerRecord } from '../../types/taskLedger';
import { shouldShowOnboardingReminder } from '../../utils/onboarding';
import { NotificationCenter } from '../NotificationCenter';

const taskLedgerState = {
  tasks: [] as TaskLedgerRecord[],
  requestCancel: vi.fn(),
  removeTask: vi.fn(),
  clearResolved: vi.fn(),
  clearSucceeded: vi.fn(),
  clearAllNonActive: vi.fn(),
};

const recoveryState = {
  isLoaded: true,
  resumeItem: vi.fn(),
  discardItem: vi.fn(),
};

const automationState = {
  notifications: [] as any[],
  dismissNotification: vi.fn(),
  retryNotification: vi.fn(),
  retryFailed: vi.fn(),
};

const batchQueueState = {
  addFiles: vi.fn(),
  removeItem: vi.fn(),
  clearCompleted: vi.fn(),
};

const onboardingState = {
  isOpen: false,
  persistedState: { version: 1, status: 'completed' },
  dismissReminder: vi.fn(),
  reopen: vi.fn(),
};

const configState = vi.hoisted(() => ({
  config: {},
}));

const dialogState = vi.hoisted(() => ({
  confirm: vi.fn(),
  alert: vi.fn(),
}));

const retryAutomationTaskFromLedgerMock = vi.fn();
const relaunchMock = vi.fn();
const showErrorMock = vi.fn();
const runGuardedQuitMock = vi.fn();

vi.mock('@tauri-apps/plugin-updater', () => ({}));

vi.mock('@tauri-apps/plugin-process', () => ({
  relaunch: (...args: unknown[]) => relaunchMock(...args),
}));

vi.mock('@tauri-apps/plugin-opener', () => ({
  openUrl: vi.fn(),
}));

vi.mock('../../services/quitGuard', () => ({
  runGuardedQuit: (...args: unknown[]) => runGuardedQuitMock(...args),
}));

vi.mock('../../services/automationTaskRetryService', () => ({
  retryAutomationTaskFromLedger: (...args: unknown[]) => retryAutomationTaskFromLedgerMock(...args),
}));

vi.mock('../../services/tauri/recognizer', async (importOriginal) => {
  const actual = await importOriginal<typeof RecognizerModule>();
  return {
    ...actual,
    cancelBatchTask: vi.fn().mockResolvedValue(undefined),
  };
});

vi.mock('../../stores/errorDialogStore', () => ({
  useErrorDialogStore: {
    getState: () => ({
      showError: showErrorMock,
    }),
  },
}));

vi.mock('../../i18n', () => ({
  default: {
    t: (key: string, options?: Record<string, unknown>) => translate(key, options),
  },
}));

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) => translate(key, options),
  }),
  initReactI18next: {
    type: '3rdParty',
    init: () => undefined,
  },
}));

vi.mock('../../stores/taskLedgerStore', () => ({
  useTaskLedgerStore: (selector: (state: typeof taskLedgerState) => unknown) =>
    selector(taskLedgerState),
}));

vi.mock('../../stores/recoveryStore', () => ({
  useRecoveryStore: Object.assign(
    (selector: (state: typeof recoveryState) => unknown) => selector(recoveryState),
    {
      getState: () => recoveryState,
    }
  ),
}));

vi.mock('../../stores/automationStore', () => ({
  useAutomationStore: Object.assign(
    (selector: (state: typeof automationState) => unknown) => selector(automationState),
    {
      getState: () => automationState,
    }
  ),
}));

vi.mock('../../stores/batchQueueStore', () => ({
  useBatchQueueStore: Object.assign(
    (selector: (state: typeof batchQueueState) => unknown) => selector(batchQueueState),
    {
      getState: () => batchQueueState,
    }
  ),
}));
vi.mock('../../stores/onboardingStore', () => ({
  useOnboardingStore: (selector: (state: typeof onboardingState) => unknown) =>
    selector(onboardingState),
}));

vi.mock('../../stores/configStore', () => ({
  useConfigStore: Object.assign((selector: any) => selector(configState), {
    getState: () => configState,
  }),
  resolveMirrorPreferencesFromConfig: () => ({
    githubMirror: 'auto',
    githubCustomMirrorUrl: null,
    huggingfaceMirror: 'auto',
    huggingfaceCustomMirrorUrl: null,
  }),
  DEFAULT_CONFIG: {},
}));

vi.mock('../../stores/dialogStore', () => ({
  useDialogStore: Object.assign((selector: any) => selector(dialogState), {
    getState: () => dialogState,
  }),
}));

vi.mock('../../utils/onboarding', () => ({
  getResumeOnboardingStep: vi.fn(() => 'microphone'),
  shouldShowOnboardingReminder: vi.fn(() => false),
}));

function interpolate(template: string, options?: Record<string, unknown>): string {
  return template.replace(/\{\{(\w+)\}\}/g, (_, key) => String(options?.[key] ?? ''));
}

function translate(key: string, options?: Record<string, unknown>): string {
  if (options?.defaultValue && typeof options.defaultValue === 'string') {
    return interpolate(options.defaultValue, options);
  }

  if (key === 'header.notifications') return 'Notifications';
  if (key === 'task_center.panel_title') return 'Task Center';
  if (key === 'task_center.empty') return 'No active tasks right now.';
  if (key === 'task_center.needs_action') return 'Needs action';
  if (key === 'task_center.active') return 'Active';
  if (key === 'task_center.recent') return 'Recent';
  if (key === 'task_center.clear_recent') return 'Clear recent';
  if (key === 'task_center.cancel_pending_hint')
    return 'Stops after the current step and skips the final writeback.';
  if (key === 'settings.update_available') return `Update ${options?.version}`;
  if (key === 'settings.update_desc_default') return 'A new version of Sona is available.';
  if (key === 'settings.update_downloading') return 'Downloading update...';
  if (key === 'settings.update_installing') return 'Installing update...';
  if (key === 'settings.update_relaunch') return 'Relaunch to update';
  if (key === 'settings.update_btn_install') return 'Install Update';
  if (key === 'settings.update_btn_relaunch') return 'Relaunch';
  if (key === 'common.cancel') return 'Cancel';
  if (key === 'common.close') return 'Close';
  if (key === 'common.resume') return 'Resume';
  if (key === 'recovery.actions.open_center') return 'Open Recovery Center';
  if (key === 'automation.retry_failed') return 'Retry Failed';
  if (key === 'automation.open_settings') return 'Open Automation';
  if (key === 'automation.notifications.failure_title')
    return `${options?.ruleName} needs attention`;
  if (key === 'automation.notifications.failure_body')
    return `${options?.count} failed file(s). Latest: ${options?.fileName}`;
  if (key === 'automation.notifications.stage_detail') return `Latest stage: ${options?.stage}`;
  if (key === 'automation.notifications.file_unknown') return 'Latest item unavailable';
  if (key === 'recovery.stage.transcribing') return 'Transcribing';
  if (key === 'first_run.banner.title') return 'Complete Setup';
  if (key === 'first_run.banner.body') return 'Recommended local models are missing.';
  if (key === 'first_run.banner.cta') return 'Continue Setup';
  if (key === 'first_run.banner.dismiss_aria_label') return 'Dismiss';
  return key;
}

function makeUpdate(version: string, overrides: Record<string, unknown> = {}) {
  return {
    currentVersion: '0.6.0',
    version,
    body: 'Release notes',
    downloadAndInstall: vi.fn().mockResolvedValue(undefined),
    ...overrides,
  };
}

function makeTask(overrides: Partial<TaskLedgerRecord> = {}): TaskLedgerRecord {
  return {
    id: 'task-1',
    kind: 'batchImport',
    status: 'running',
    title: 'meeting.wav',
    progress: 25,
    createdAt: 100,
    updatedAt: 100,
    retryable: true,
    cancelable: true,
    recoverable: false,
    filePath: 'C:\\audio\\meeting.wav',
    ...overrides,
  };
}

function resetUpdaterStore() {
  useAppUpdaterStore.setState({
    status: 'idle',
    error: null,
    updateInfo: null,
    progress: 0,
    downloadedBytes: 0,
    totalBytes: null,
    isVerifying: false,
    installDeferred: false,
    lastCheckedAt: null,
    lastApplyError: null,
    dismissedVersion: null,
    notificationVisible: false,
    hasAutoCheckedThisSession: false,
    isRelaunching: false,
    releaseNotesModal: null,
  });
}

describe('NotificationCenter task center', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    taskLedgerState.tasks = [];
    recoveryState.isLoaded = true;
    automationState.notifications = [];
    onboardingState.isOpen = false;
    onboardingState.persistedState = { version: 1, status: 'completed' };
    useModelDownloadStore.setState({ downloads: {}, catalogRevision: 0 });
    vi.mocked(shouldShowOnboardingReminder).mockReturnValue(false);
    retryAutomationTaskFromLedgerMock.mockResolvedValue(undefined);
    resetUpdaterStore();
    useSpeakerNotificationStore.getState().dismissNotice();
    configState.config = {};
    useNotificationPanelStore.getState().close();
    runGuardedQuitMock.mockImplementation(async (onExit: () => Promise<void>) => {
      await onExit();
      return true;
    });
  });

  it('shows an empty task center with no badge when there is no active or actionable task', () => {
    const { container } = render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    expect(container.querySelector('.notification-center-trigger-badge')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    screen.getByRole('dialog', { name: 'Task Center' });
    screen.getByText('No active tasks right now.');
  });

  it('groups task ledger records into Needs action, Active, and Recent sections', () => {
    taskLedgerState.tasks = [
      makeTask({ id: 'active-task', status: 'running', title: 'active.wav', updatedAt: 300 }),
      makeTask({
        id: 'failed-task',
        status: 'failed',
        title: 'failed.wav',
        updatedAt: 200,
        errorMessage: 'Transcription failed',
      }),
      makeTask({
        id: 'recent-task',
        status: 'succeeded',
        title: 'done.wav',
        progress: 100,
        updatedAt: 100,
      }),
    ];

    const { container } = render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    expect(container.querySelector('.notification-center-trigger-badge')?.textContent).toBe('2');

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    screen.getByText('Needs action');
    screen.getByText('Active');
    screen.getByText('Recent');
    screen.getByText('failed.wav');
    screen.getByText('active.wav');
    screen.getByText('done.wav');
    screen.getByText('Transcription failed');
  });

  it('requests soft cancellation for active ledger tasks', () => {
    taskLedgerState.tasks = [
      makeTask({ id: 'active-task', status: 'running', title: 'active.wav' }),
    ];

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));

    expect(taskLedgerState.requestCancel).toHaveBeenCalledWith('active-task');
  });

  it('explains that cancel-requested LLM tasks stop after the current step', () => {
    taskLedgerState.tasks = [
      makeTask({
        id: 'llm-stopping',
        kind: 'llmSummary',
        status: 'cancelRequested',
        title: 'AI Summary',
        cancelable: false,
      }),
    ];

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    screen.getByText('Stops after the current step and skips the final writeback.');
  });

  it('resumes and discards individual recovery tasks from the task center', () => {
    taskLedgerState.tasks = [
      makeTask({
        id: 'recovery-recovery-1',
        kind: 'recovery',
        status: 'recoverable',
        title: 'recover.wav',
        recoverable: true,
        cancelable: false,
      }),
    ];

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));
    fireEvent.click(screen.getByRole('button', { name: 'Resume' }));
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));

    expect(recoveryState.resumeItem).toHaveBeenCalledWith('recovery-1');
    expect(recoveryState.discardItem).toHaveBeenCalledWith('recovery-1');
  });

  it('opens the recovery center from individual recovery ledger tasks', () => {
    taskLedgerState.tasks = [
      makeTask({
        id: 'recovery-recovery-1',
        kind: 'recovery',
        status: 'recoverable',
        title: 'recover.wav',
        recoverable: true,
        cancelable: false,
      }),
    ];
    const onOpenRecoveryCenter = vi.fn();

    render(
      <NotificationCenter
        onOpenRecoveryCenter={onOpenRecoveryCenter}
        onOpenAutomationSettings={vi.fn()}
      />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));
    fireEvent.click(screen.getByRole('button', { name: 'Open Recovery Center' }));

    expect(onOpenRecoveryCenter).toHaveBeenCalled();
    expect(screen.queryByRole('dialog', { name: 'Task Center' })).toBeNull();
  });

  it('shows only the recoverable entry when a stale batch task exists for the same recovery item', () => {
    taskLedgerState.tasks = [
      makeTask({
        id: 'batch-recovery-1',
        kind: 'batchImport',
        status: 'pending',
        title: 'recover.wav',
        progress: 0,
        cancelable: true,
        recoverable: false,
        stage: 'transcribing',
      }),
      makeTask({
        id: 'recovery-recovery-1',
        kind: 'recovery',
        status: 'recoverable',
        title: 'recover.wav',
        progress: 25,
        recoverable: true,
        cancelable: false,
        stage: 'transcribing',
      }),
    ];

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    expect(screen.getAllByText('recover.wav')).toHaveLength(1);
    screen.getByText(/Recovery .* Recoverable/);
    expect(screen.queryByText(/Batch import .* Pending/)).toBeNull();
  });

  it('hides stale recovery-related ledger tasks until recovery state has loaded', () => {
    recoveryState.isLoaded = false;
    taskLedgerState.tasks = [
      makeTask({
        id: 'batch-recovery-1',
        kind: 'batchImport',
        status: 'interrupted',
        title: 'recover.wav',
        stage: 'transcribing',
      }),
      makeTask({
        id: 'automation-recovery-2',
        kind: 'automation',
        status: 'running',
        title: 'automation.wav',
        automationRuleId: 'rule-1',
        sourceFingerprint: 'fp-1',
        stage: 'transcribing',
      }),
      makeTask({
        id: 'llm-current',
        kind: 'llmSummary',
        status: 'failed',
        title: 'Summary',
      }),
    ];

    const { container } = render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    expect(container.querySelector('.notification-center-trigger-badge')?.textContent).toBe('1');

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    expect(screen.queryByText('recover.wav')).toBeNull();
    expect(screen.queryByText('automation.wav')).toBeNull();
    screen.getByText('Summary');
  });

  it('retries failed batch ledger tasks through the batch queue', async () => {
    taskLedgerState.tasks = [
      makeTask({
        id: 'batch-failed',
        status: 'failed',
        title: 'failed.wav',
        filePath: 'C:\\audio\\failed.wav',
        projectId: 'project-2',
      }),
    ];

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
      await Promise.resolve();
    });

    expect(batchQueueState.addFiles).toHaveBeenCalledWith(['C:\\audio\\failed.wav'], {
      projectId: 'project-2',
    });
    expect(taskLedgerState.removeTask).toHaveBeenCalledWith('batch-failed');
  });

  it('opens automation settings for rule-level automation failures without retry metadata', async () => {
    const onOpenAutomationSettings = vi.fn();
    taskLedgerState.tasks = [
      makeTask({
        id: 'automation-failed',
        kind: 'automation',
        status: 'failed',
        title: 'watch.wav',
        automationRuleId: 'rule-1',
        filePath: undefined,
      }),
    ];

    render(
      <NotificationCenter
        onOpenRecoveryCenter={vi.fn()}
        onOpenAutomationSettings={onOpenAutomationSettings}
      />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Open Automation' }));
      await Promise.resolve();
    });

    expect(onOpenAutomationSettings).toHaveBeenCalled();
    expect(taskLedgerState.removeTask).not.toHaveBeenCalledWith('automation-failed');
  });

  it('keeps visible updates as transient task center entries', () => {
    useAppUpdaterStore.setState({
      status: 'available',
      updateInfo: makeUpdate('1.2.3') as any,
      notificationVisible: true,
    });

    const { container } = render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    expect(container.querySelector('.notification-center-trigger-badge')?.textContent).toBe('1');

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    screen.getByText('Update 1.2.3');
    screen.getByRole('button', { name: 'Release notes' });
    screen.getByRole('button', { name: 'Install Update' });
  });

  it('opens ReleaseNotesModal from the update card', () => {
    useAppUpdaterStore.setState({
      status: 'available',
      updateInfo: makeUpdate('1.2.4', {
        body: '### Features\n\n- **desktop:** new viewer',
        date: '2026-10-08',
      }) as any,
      notificationVisible: true,
      releaseNotesModal: null,
    });

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    expect(screen.getByText('A new version of Sona is available.')).toBeDefined();
    expect(screen.queryByText(/new viewer/)).toBeNull();
    expect(screen.queryByText(/### Features/)).toBeNull();
    expect(screen.queryByRole('button', { name: 'task_center.expand' })).toBeNull();
    expect(screen.queryByText(/Updated to v1.2.3/)).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Release notes' }));
    expect(useAppUpdaterStore.getState().releaseNotesModal).toEqual({
      version: '1.2.4',
      body: '### Features\n\n- **desktop:** new viewer',
      date: '2026-10-08',
      source: 'update',
    });
  });

  it('shows cancel action, progressbar aria attributes, and byte progress while downloading', () => {
    useAppUpdaterStore.setState({
      status: 'downloading',
      updateInfo: makeUpdate('1.2.3') as any,
      progress: 50,
      downloadedBytes: 5 * 1024 * 1024,
      totalBytes: 10 * 1024 * 1024,
      isVerifying: false,
      notificationVisible: true,
    });

    const { rerender } = render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    const cancelButton = screen.getByRole('button', {
      name: 'Cancel',
    }) as HTMLButtonElement;

    expect(cancelButton.disabled).toBe(false);
    expect(screen.queryByRole('button', { name: 'Close' })).toBeNull();
    expect(screen.getByText('5.0 MB / 10.0 MB (50%)')).toBeDefined();
    const progressbar = screen.getByRole('progressbar');
    expect(progressbar.getAttribute('aria-valuenow')).toBe('50');
    expect(progressbar.getAttribute('aria-valuetext')).toBe('5.0 MB / 10.0 MB (50%)');

    useAppUpdaterStore.setState({ isVerifying: true });
    rerender(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );
    const indeterminateBar = screen.getByRole('progressbar');
    expect(indeterminateBar.getAttribute('aria-valuenow')).toBeNull();
    expect(indeterminateBar.className).toBe('progress-bar');
    expect(indeterminateBar.querySelector('.progress-bar-indeterminate')).not.toBeNull();
  });

  it('does not render legacy automation session notifications in the task center', async () => {
    automationState.notifications = [
      {
        id: 'automation-failure-rule-2',
        kind: 'failure',
        ruleId: 'rule-2',
        ruleName: 'Failure Rule',
        count: 1,
        latestFilePath: 'C:\\watch\\failed.wav',
        latestStage: 'transcribing',
        latestMessage: 'Transcription failed',
        createdAt: 9,
        updatedAt: 11,
        retryable: true,
      },
    ];

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    expect(screen.queryByText('Failure Rule needs attention')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Retry Failed' })).toBeNull();
    screen.getByText('No active tasks right now.');
  });

  it('retries failed automation ledger file tasks through the task retry service', async () => {
    const task = makeTask({
      id: 'automation-failed-file',
      kind: 'automation',
      status: 'failed',
      title: 'failed.wav',
      automationRuleId: 'rule-2',
      filePath: 'C:\\watch\\failed.wav',
    });
    taskLedgerState.tasks = [task];

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
      await Promise.resolve();
    });

    expect(retryAutomationTaskFromLedgerMock).toHaveBeenCalledWith(task);
    expect(taskLedgerState.removeTask).toHaveBeenCalledWith('automation-failed-file');
  });

  it('updates the transient update task while installing and then offers relaunch', async () => {
    const downloadAndInstall = vi.fn().mockImplementation(async (onEvent: any) => {
      onEvent({ event: 'Started', data: { contentLength: 100 } });
      onEvent({ event: 'Progress', data: { chunkLength: 40 } });
      onEvent({ event: 'Progress', data: { chunkLength: 60 } });
      onEvent({ event: 'Finished' });
    });

    useAppUpdaterStore.setState({
      status: 'available',
      updateInfo: makeUpdate('1.2.3', { downloadAndInstall }) as any,
      notificationVisible: true,
    });

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Install Update' }));
      await Promise.resolve();
    });

    await waitFor(() => {
      expect(downloadAndInstall).toHaveBeenCalled();
      expect(useAppUpdaterStore.getState().status).toBe('downloaded');
      screen.getByText('Relaunch to update');
      screen.getByRole('button', { name: 'Relaunch' });
    });
  });

  it('renders a high-priority onboarding reminder when setup is incomplete', () => {
    vi.mocked(shouldShowOnboardingReminder).mockReturnValue(true);
    onboardingState.persistedState = { version: 1, status: 'pending' };

    const { container } = render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    expect(container.querySelector('.notification-center-trigger-badge')?.textContent).toBe('1');

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    screen.getByText('Complete Setup');
    screen.getByText('Recommended local models are missing.');
    screen.getByRole('button', { name: 'Continue Setup' });
    screen.getByRole('button', { name: 'Close' });
  });

  it('renders the clear menu when clearable tasks exist and allows clearing succeeded or all', () => {
    taskLedgerState.tasks = [
      makeTask({ id: 'succeeded-1', status: 'succeeded', title: 'done.wav' }),
      makeTask({ id: 'cancelled-1', status: 'cancelled', title: 'stopped.wav' }),
    ];

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    const clearTrigger = screen.getByTestId('notification-clear-trigger');
    expect(clearTrigger).toBeDefined();

    // Open dropdown
    fireEvent.click(clearTrigger);

    const menu = screen.getByRole('menu', { name: 'Clear options' });
    expect(menu).toBeDefined();

    const clearSucceededBtn = screen.getByRole('menuitem', {
      name: /Clear succeeded/i,
    }) as HTMLButtonElement;
    const clearAllBtn = screen.getByRole('menuitem', { name: /Clear all/i }) as HTMLButtonElement;

    expect(clearSucceededBtn.disabled).toBe(false);
    expect(clearAllBtn.disabled).toBe(false);

    // Click clear succeeded
    fireEvent.click(clearSucceededBtn);
    expect(taskLedgerState.clearSucceeded).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('menu', { name: 'Clear options' })).toBeNull();
  });

  it('disables "Clear succeeded" when there are only failed/non-succeeded tasks', () => {
    taskLedgerState.tasks = [makeTask({ id: 'failed-1', status: 'failed', title: 'error.wav' })];

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    const clearTrigger = screen.getByTestId('notification-clear-trigger');
    fireEvent.click(clearTrigger);

    const clearSucceededBtn = screen.getByRole('menuitem', {
      name: /Clear succeeded/i,
    }) as HTMLButtonElement;
    const clearAllBtn = screen.getByRole('menuitem', { name: /Clear all/i }) as HTMLButtonElement;

    expect(clearSucceededBtn.disabled).toBe(true);
    expect(clearAllBtn.disabled).toBe(false);

    fireEvent.click(clearAllBtn);
    expect(taskLedgerState.clearAllNonActive).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('menu', { name: 'Clear options' })).toBeNull();
  });

  it('closes the clear dropdown on Escape without closing the notification center panel', () => {
    taskLedgerState.tasks = [
      makeTask({ id: 'succeeded-1', status: 'succeeded', title: 'done.wav' }),
    ];

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    const clearTrigger = screen.getByTestId('notification-clear-trigger');
    fireEvent.click(clearTrigger);

    expect(screen.getByRole('menu', { name: 'Clear options' })).toBeDefined();

    fireEvent.keyDown(document, { key: 'Escape' });

    // Menu is closed
    expect(screen.queryByRole('menu', { name: 'Clear options' })).toBeNull();
    // Panel remains open
    expect(screen.getByRole('dialog', { name: 'Task Center' })).toBeDefined();
  });

  it('renders unified model download in-progress notification with cancel action', () => {
    useModelDownloadStore.getState().startDownload({
      modelId: 'sensevoice',
      modelName: 'SenseVoice',
      downloadId: 'dl-sv-1',
    });
    useModelDownloadStore.getState().updateProgress('dl-sv-1', {
      progress: 42,
      downloadedBytes: 65 * 1024 * 1024,
      totalBytes: 155 * 1024 * 1024,
      speed: '4.2 MB/s',
    });

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    screen.getByText('Downloading SenseVoice…');
    screen.getByText('42%');
    screen.getByRole('button', { name: 'Cancel' });
  });

  it('renders unified model download completed notification with dismiss button', () => {
    useModelDownloadStore.getState().startDownload({
      modelId: 'sensevoice',
      modelName: 'SenseVoice',
      downloadId: 'dl-sv-done',
    });
    useModelDownloadStore.getState().completeDownload('sensevoice', 'dl-sv-done');

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    screen.getByText('SenseVoice ready');
    screen.getByText('Model installed and ready to use.');
    screen.getByRole('button', { name: 'Close' });
  });

  it('renders unified model download failed notification with retry button', () => {
    const onRetry = vi.fn();
    useModelDownloadStore.getState().startDownload({
      modelId: 'sensevoice',
      modelName: 'SenseVoice',
      downloadId: 'dl-sv-fail',
      onRetry,
    });
    useModelDownloadStore.getState().failDownload('sensevoice', 'Network timeout', 'dl-sv-fail');

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    screen.getByText('SenseVoice download failed');
    screen.getByText('Failed to complete model download.');
    screen.getByText('Network timeout');
    const retryBtn = screen.getByRole('button', { name: 'Retry' });
    fireEvent.click(retryBtn);
    expect(onRetry).toHaveBeenCalledTimes(1);
  });
  it('closes a failed batch task via the card close button and removes queue item', () => {
    taskLedgerState.tasks = [
      makeTask({
        id: 'batch-item-42',
        kind: 'batchImport',
        status: 'failed',
        title: 'failed-meeting.wav',
        filePath: 'C:\\audio\\failed-meeting.wav',
        retryable: true,
      }),
    ];

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    screen.getByText('failed-meeting.wav');
    screen.getByRole('button', { name: 'Retry' });
    const closeBtn = screen.getByRole('button', { name: 'Close' });
    fireEvent.click(closeBtn);

    expect(batchQueueState.removeItem).toHaveBeenCalledWith('item-42');
    expect(taskLedgerState.removeTask).toHaveBeenCalledWith('batch-item-42');
  });
  it('renders a singleton notification card when speaker diarization is degraded multiple times', () => {
    const onOpenSettingsTab = vi.fn();
    configState.config = {
      batchSpeakerDiarizationEnabled: true,
    };
    act(() => {
      useSpeakerNotificationStore.getState().triggerDegraded();
      useSpeakerNotificationStore.getState().triggerDegraded();
      useSpeakerNotificationStore.getState().triggerDegraded();
    });
    render(
      <NotificationCenter
        onOpenRecoveryCenter={vi.fn()}
        onOpenAutomationSettings={vi.fn()}
        onOpenSettingsTab={onOpenSettingsTab}
      />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    // Assert only one card exists
    const titles = screen.getAllByText('Speaker Diarization Skipped');
    expect(titles).toHaveLength(1);

    // Assert Go to Settings action
    const settingsBtn = screen.getByRole('button', { name: 'Go to Settings' });
    fireEvent.click(settingsBtn);
    expect(onOpenSettingsTab).toHaveBeenCalledWith('models');
  });

  it('dismisses speaker degradation notice via dismiss button', () => {
    configState.config = {
      batchSpeakerDiarizationEnabled: true,
    };
    act(() => {
      useSpeakerNotificationStore.getState().triggerDegraded();
    });

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));
    expect(screen.queryByText('Speaker Diarization Skipped')).not.toBeNull();

    const dismissBtn = screen.getByRole('button', { name: 'Dismiss' });
    fireEvent.click(dismissBtn);

    expect(useSpeakerNotificationStore.getState().hasDegradedNotice).toBe(false);
  });

  it('renders degradation notification for live diarization when batch diarization is disabled', () => {
    configState.config = {
      liveSpeakerDiarizationEnabled: true,
      batchSpeakerDiarizationEnabled: false,
    };
    act(() => {
      useSpeakerNotificationStore.getState().triggerDegraded();
    });

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));
    expect(screen.queryByText('Speaker Diarization Skipped')).not.toBeNull();
  });

  it('auto-dismisses degradation notification when models are configured or diarization is disabled', () => {
    configState.config = {
      liveSpeakerDiarizationEnabled: true,
      batchSpeakerDiarizationEnabled: false,
    };
    act(() => {
      useSpeakerNotificationStore.getState().triggerDegraded();
    });

    const { rerender } = render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    expect(useSpeakerNotificationStore.getState().hasDegradedNotice).toBe(true);

    act(() => {
      configState.config = {
        liveSpeakerDiarizationEnabled: true,
        liveSpeakerEmbeddingModelPath: '/models/live-embedding.onnx',
        batchSpeakerDiarizationEnabled: false,
      };
    });

    rerender(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    expect(useSpeakerNotificationStore.getState().hasDegradedNotice).toBe(false);
  });
  it('does not prematurely auto-dismiss degradation notification when global diarization is disabled', () => {
    configState.config = {
      liveSpeakerDiarizationEnabled: false,
      batchSpeakerDiarizationEnabled: false,
    };
    act(() => {
      useSpeakerNotificationStore.getState().triggerDegraded();
    });

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    expect(useSpeakerNotificationStore.getState().hasDegradedNotice).toBe(true);
    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));
    expect(screen.queryByText('Speaker Diarization Skipped')).not.toBeNull();
  });

  it('auto-dismisses degradation notification when diarization is disabled via config update', () => {
    configState.config = {
      liveSpeakerDiarizationEnabled: true,
      batchSpeakerDiarizationEnabled: false,
    };
    act(() => {
      useSpeakerNotificationStore.getState().triggerDegraded();
    });

    const { rerender } = render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    expect(useSpeakerNotificationStore.getState().hasDegradedNotice).toBe(true);

    act(() => {
      configState.config = {
        liveSpeakerDiarizationEnabled: false,
        batchSpeakerDiarizationEnabled: false,
      };
    });

    rerender(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    expect(useSpeakerNotificationStore.getState().hasDegradedNotice).toBe(false);
  });

  it('falls back to onOpenModelSettings when onOpenSettingsTab is not provided', () => {
    const onOpenModelSettings = vi.fn();
    configState.config = {
      batchSpeakerDiarizationEnabled: true,
    };
    act(() => {
      useSpeakerNotificationStore.getState().triggerDegraded();
    });

    render(
      <NotificationCenter
        onOpenRecoveryCenter={vi.fn()}
        onOpenAutomationSettings={vi.fn()}
        onOpenModelSettings={onOpenModelSettings}
      />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));
    const settingsBtn = screen.getByRole('button', { name: 'Go to Settings' });
    fireEvent.click(settingsBtn);
    expect(onOpenModelSettings).toHaveBeenCalled();
  });

  it('aggregates multiple active batch tasks into 1 card with badge count 1 and supports Cancel All', async () => {
    taskLedgerState.tasks = [
      makeTask({
        id: 'batch-1',
        status: 'running',
        title: 'one.wav',
        progress: 50,
        updatedAt: 300,
      }),
      makeTask({ id: 'batch-2', status: 'pending', title: 'two.wav', progress: 0, updatedAt: 200 }),
      makeTask({
        id: 'batch-3',
        status: 'pending',
        title: 'three.wav',
        progress: 0,
        updatedAt: 100,
      }),
    ];

    const { container } = render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    expect(container.querySelector('.notification-center-trigger-badge')?.textContent).toBe('1');

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    screen.getByText('Batch transcription · 3 files');
    expect(screen.queryByText('two.wav')).toBeNull();

    // Expand file list
    fireEvent.click(screen.getByRole('button', { name: 'Files (3)' }));
    screen.getByText('one.wav');
    screen.getByText('two.wav');
    screen.getByText('three.wav');

    // Cancel All
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Cancel All' }));
      await Promise.resolve();
    });

    expect(taskLedgerState.requestCancel).toHaveBeenCalledTimes(3);
    expect(taskLedgerState.requestCancel).toHaveBeenCalledWith('batch-1');
    expect(taskLedgerState.requestCancel).toHaveBeenCalledWith('batch-2');
    expect(taskLedgerState.requestCancel).toHaveBeenCalledWith('batch-3');
  });

  it('aggregates failed batch tasks and supports Retry All and group Close', async () => {
    taskLedgerState.tasks = [
      makeTask({
        id: 'batch-f1',
        status: 'failed',
        title: 'f1.wav',
        filePath: 'C:\\audio\\f1.wav',
        updatedAt: 200,
      }),
      makeTask({
        id: 'batch-f2',
        status: 'failed',
        title: 'f2.wav',
        filePath: 'C:\\audio\\f2.wav',
        updatedAt: 100,
      }),
    ];

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));
    screen.getByText('Batch transcription · 2 files failed');

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Retry All' }));
      await Promise.resolve();
    });

    expect(batchQueueState.addFiles).toHaveBeenCalledTimes(2);
    expect(taskLedgerState.removeTask).toHaveBeenCalledWith('batch-f1');
    expect(taskLedgerState.removeTask).toHaveBeenCalledWith('batch-f2');

    vi.clearAllMocks();
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Close' }));
      await Promise.resolve();
    });
    expect(batchQueueState.removeItem).toHaveBeenCalledWith('f1');
    expect(batchQueueState.removeItem).toHaveBeenCalledWith('f2');
  });

  it('awaits recovery item discard sequentially during Clear all and skips clearAllNonActive on discard error', async () => {
    taskLedgerState.tasks = [
      makeTask({
        id: 'recovery-r1',
        kind: 'recovery',
        status: 'recoverable',
        title: 'r1.wav',
        recoverable: true,
      }),
      makeTask({
        id: 'batch-done',
        kind: 'batchImport',
        status: 'succeeded',
        title: 'done.wav',
      }),
    ];
    recoveryState.discardItem.mockRejectedValueOnce(new Error('disk error'));

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));
    fireEvent.click(screen.getByTestId('notification-clear-trigger'));

    await act(async () => {
      fireEvent.click(screen.getByRole('menuitem', { name: /Clear all/i }));
      await Promise.resolve();
    });

    expect(recoveryState.discardItem).toHaveBeenCalledWith('r1');
    expect(taskLedgerState.clearAllNonActive).not.toHaveBeenCalled();
    expect(taskLedgerState.removeTask).toHaveBeenCalledWith('batch-done');
  });

  it('refreshes relative timestamp labels when the panel is opened later', () => {
    const baseTime = 1_760_000_000_000;
    const nowSpy = vi.spyOn(Date, 'now').mockReturnValue(baseTime);

    taskLedgerState.tasks = [
      makeTask({
        id: 'recent-task',
        status: 'succeeded',
        title: 'done.wav',
        progress: 100,
        updatedAt: baseTime,
      }),
    ];

    render(
      <NotificationCenter onOpenRecoveryCenter={vi.fn()} onOpenAutomationSettings={vi.fn()} />
    );

    // Advance clock by 5 minutes before opening the panel
    nowSpy.mockReturnValue(baseTime + 5 * 60_000);
    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));

    screen.getByText('5m ago');
    nowSpy.mockRestore();
  });

  it('opens diagnostics from failed batch tasks when onOpenDiagnostics is provided', () => {
    const onOpenDiagnostics = vi.fn();
    taskLedgerState.tasks = [
      makeTask({
        id: 'batch-failed',
        kind: 'batchImport',
        status: 'failed',
        title: 'broken.wav',
        filePath: 'C:\\audio\\broken.wav',
      }),
    ];

    render(
      <NotificationCenter
        onOpenRecoveryCenter={vi.fn()}
        onOpenAutomationSettings={vi.fn()}
        onOpenDiagnostics={onOpenDiagnostics}
      />
    );

    fireEvent.click(screen.getByRole('button', { name: 'Notifications' }));
    fireEvent.click(screen.getByRole('button', { name: 'Open Diagnostics' }));

    expect(onOpenDiagnostics).toHaveBeenCalledTimes(1);
    expect(useNotificationPanelStore.getState().isOpen).toBe(false);
  });
});
