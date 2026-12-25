import { render } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { TaskLedgerRecord } from '../../../types/taskLedger';
import { adaptOnboardingEntry } from '../onboardingAdapter';
import { adaptSpeakerDegradedEntry } from '../speakerDiarizationAdapter';
import { adaptTaskLedgerEntries, formatNotificationTimestamp } from '../taskLedgerAdapter';
import { adaptUpdateEntry } from '../updateAdapter';

function interpolate(template: string, options?: Record<string, unknown>): string {
  return template.replace(/\{\{(\w+)\}\}/g, (_, key) => String(options?.[key] ?? ''));
}

const mockT = ((
  key: string,
  options?: { defaultValue?: string; stage?: string } & Record<string, unknown>
) => {
  if (options?.defaultValue) return interpolate(options.defaultValue, options);
  if (options?.stage) return options.stage;
  return key;
}) as any;

describe('Notification Adapters Evaluation', () => {
  const mockActionRegistry = {
    getOnboardingReminderActions: vi.fn(() => ({
      row: [],
      close: undefined,
    })),
    getLedgerTaskActions: vi.fn(() => ({
      row: [],
      close: undefined,
    })),
    getUpdateTaskActions: vi.fn(() => ({
      row: [],
      close: undefined,
    })),
  } as any;

  describe('adaptOnboardingEntry', () => {
    it('adapts onboarding reminder banner', () => {
      const entry = adaptOnboardingEntry(false, true, mockT, mockActionRegistry);
      expect(entry).not.toBeNull();
      expect(entry?.id).toBe('onboarding');
      expect(entry?.source).toBe('onboarding');
      expect(entry?.tone).toBe('accent');
      expect(entry?.detail).toBeUndefined();
    });

    it('returns null if onboarding is open or should not show', () => {
      expect(adaptOnboardingEntry(true, true, mockT, mockActionRegistry)).toBeNull();
      expect(adaptOnboardingEntry(false, false, mockT, mockActionRegistry)).toBeNull();
    });
  });

  describe('adaptTaskLedgerEntries', () => {
    it('adapts failed task and trims error message in detail', () => {
      const task: TaskLedgerRecord = {
        id: 'task-1',
        kind: 'batchImport',
        status: 'failed',
        title: 'interview.wav',
        progress: 0,
        createdAt: 1000,
        updatedAt: 2000,
        retryable: true,
        cancelable: false,
        recoverable: false,
        errorMessage: '  ConnectionRefusedError: [Errno 111]  \n\n ',
      };

      const [entry] = adaptTaskLedgerEntries([task], true, mockT, mockActionRegistry);
      expect(entry).toBeDefined();
      expect(entry.tone).toBe('error');
      expect(entry.detail).toBe('ConnectionRefusedError: [Errno 111]');
    });

    it('adapts cancel pending LLM task with hint in detail', () => {
      const task: TaskLedgerRecord = {
        id: 'llm-1',
        kind: 'llmPolish',
        status: 'cancelRequested',
        title: 'Polish note',
        progress: 50,
        createdAt: 1000,
        updatedAt: 2000,
        retryable: false,
        cancelable: false,
        recoverable: false,
      };

      const [entry] = adaptTaskLedgerEntries([task], true, mockT, mockActionRegistry);
      expect(entry).toBeDefined();
      expect(entry.detail).toBe('Stops after the current step and skips the final writeback.');
    });

    it('adapts unresumable recovery task with source missing error in detail', () => {
      const task: TaskLedgerRecord = {
        id: 'recovery-1',
        kind: 'recovery',
        status: 'recoverable',
        title: 'lost.wav',
        progress: 10,
        createdAt: 1000,
        updatedAt: 2000,
        retryable: false,
        cancelable: false,
        recoverable: false,
        errorMessage: 'Source file is missing.',
      };

      const [entry] = adaptTaskLedgerEntries([task], true, mockT, mockActionRegistry);
      expect(entry).toBeDefined();
      expect(entry.detail).toBe('Source file is missing.');
    });

    it('suppresses leaked terminal or stale stages on completed batch tasks', () => {
      const task: TaskLedgerRecord = {
        id: 'batch-done-1',
        kind: 'batchImport',
        status: 'succeeded',
        title: 'meeting.wav',
        progress: 100,
        createdAt: 1000,
        updatedAt: 2000,
        retryable: false,
        cancelable: false,
        recoverable: false,
        stage: 'completed',
      };

      const [entry] = adaptTaskLedgerEntries([task], true, mockT, mockActionRegistry);
      expect(entry.body).toBe('Batch import · Succeeded');
      expect(entry.detail).toBeNull();
    });

    it('localizes generic LLM task titles and includes target language for translate', () => {
      const tasks: TaskLedgerRecord[] = [
        {
          id: 'llm-polish-1',
          kind: 'llmPolish',
          status: 'running',
          title: 'LLM Polish',
          progress: 40,
          createdAt: 1000,
          updatedAt: 2000,
          retryable: true,
          cancelable: true,
          recoverable: false,
        },
        {
          id: 'llm-translate-1',
          kind: 'llmTranslate',
          status: 'succeeded',
          title: 'Translate',
          targetLanguage: 'ja',
          progress: 100,
          createdAt: 1000,
          updatedAt: 3000,
          retryable: false,
          cancelable: false,
          recoverable: false,
        },
      ];

      const entries = adaptTaskLedgerEntries(tasks, true, mockT, mockActionRegistry);
      const polishEntry = entries.find((e) => e.id === 'llm-polish-1');
      const translateEntry = entries.find((e) => e.id === 'llm-translate-1');

      expect(polishEntry?.title).toBe('LLM polish');
      expect(polishEntry?.body).toBe('Running');
      expect(translateEntry?.title).toBe('Translation (ja)');
      expect(translateEntry?.body).toBe('Succeeded');
    });

    it('aggregates 2 or more batchImport tasks per priority bucket and keeps 1 ungrouped', () => {
      const tasks: TaskLedgerRecord[] = [
        {
          id: 'batch-1',
          kind: 'batchImport',
          status: 'running',
          title: 'a.wav',
          progress: 60,
          createdAt: 1000,
          updatedAt: 3000,
          retryable: true,
          cancelable: true,
          recoverable: false,
        },
        {
          id: 'batch-2',
          kind: 'batchImport',
          status: 'pending',
          title: 'b.wav',
          progress: 0,
          createdAt: 1000,
          updatedAt: 2000,
          retryable: true,
          cancelable: true,
          recoverable: false,
        },
        {
          id: 'batch-3',
          kind: 'batchImport',
          status: 'succeeded',
          title: 'c.wav',
          progress: 100,
          createdAt: 1000,
          updatedAt: 1500,
          retryable: false,
          cancelable: false,
          recoverable: false,
        },
      ];

      const entries = adaptTaskLedgerEntries(tasks, true, mockT, mockActionRegistry);
      expect(entries).toHaveLength(2);

      const activeGroup = entries.find((e) => e.id === 'group-batchImport-active');
      expect(activeGroup).toBeDefined();
      expect(activeGroup?.title).toBe('Batch transcription · 2 files');
      expect(activeGroup?.progress).toBe(30);
      expect(activeGroup?.items).toHaveLength(2);

      const singleDone = entries.find((e) => e.id === 'batch-3');
      expect(singleDone).toBeDefined();
      expect(singleDone?.title).toBe('c.wav');
    });

    it('aggregates automation tasks per ruleId with resolved rule name', () => {
      const tasks: TaskLedgerRecord[] = [
        {
          id: 'batch-auto-1',
          kind: 'automation',
          status: 'failed',
          title: 'one.wav',
          automationRuleId: 'rule-podcast',
          errorMessage: 'ASR error',
          progress: 0,
          createdAt: 1000,
          updatedAt: 2000,
          retryable: true,
          cancelable: false,
          recoverable: false,
        },
        {
          id: 'batch-auto-2',
          kind: 'automation',
          status: 'failed',
          title: 'two.wav',
          automationRuleId: 'rule-podcast',
          errorMessage: 'Timeout',
          progress: 0,
          createdAt: 1000,
          updatedAt: 3000,
          retryable: true,
          cancelable: false,
          recoverable: false,
        },
      ];

      const entries = adaptTaskLedgerEntries(tasks, true, mockT, mockActionRegistry, {
        ruleNameById: { 'rule-podcast': 'Podcast Watch' },
      });

      expect(entries).toHaveLength(1);
      expect(entries[0].id).toBe('group-automation-rule-podcast-action');
      expect(entries[0].title).toBe('Podcast Watch · 2 files failed');
      expect(entries[0].items).toHaveLength(2);
    });

    it('keeps sub-item close in closeAction and omits redundant openTarget actions in aggregated recovery groups', () => {
      const recoveryRegistry = {
        ...mockActionRegistry,
        getLedgerTaskActions: vi.fn((task: TaskLedgerRecord) => ({
          row: [
            { id: 'resume', label: 'Resume', variant: 'primary', run: vi.fn() },
            { id: 'openTarget', label: 'Open Recovery Center', variant: 'secondary', run: vi.fn() },
          ],
          close: { id: 'close', label: 'Close', variant: 'soft', run: vi.fn() },
          taskId: task.id,
        })),
      } as any;

      const tasks: TaskLedgerRecord[] = [
        {
          id: 'recovery-1',
          kind: 'recovery',
          status: 'recoverable',
          title: 'a.wav',
          progress: 20,
          createdAt: 1000,
          updatedAt: 2000,
          retryable: true,
          cancelable: false,
          recoverable: true,
        },
        {
          id: 'recovery-2',
          kind: 'recovery',
          status: 'recoverable',
          title: 'b.wav',
          progress: 30,
          createdAt: 1000,
          updatedAt: 3000,
          retryable: true,
          cancelable: false,
          recoverable: true,
        },
      ];

      const entries = adaptTaskLedgerEntries(tasks, true, mockT, recoveryRegistry);
      expect(entries).toHaveLength(1);
      expect(entries[0].items?.[0].actions?.map((a) => a.id)).toEqual(['resume']);
      expect(entries[0].items?.[0].closeAction?.id).toBe('close');
    });
  });

  describe('formatNotificationTimestamp', () => {
    it('formats recent real timestamps and skips synthetic small test timestamps', () => {
      const now = 1_760_000_000_000;
      expect(formatNotificationTimestamp(1000, now, mockT)).toBeNull();
      expect(formatNotificationTimestamp(now - 15_000, now, mockT)).toBe('Just now');
      expect(formatNotificationTimestamp(now - 5 * 60_000, now, mockT)).toBe('5m ago');
      expect(formatNotificationTimestamp(now - 2 * 3_600_000, now, mockT)).toBe('2h ago');
    });
  });

  describe('adaptSpeakerDegradedEntry & pinnedRank', () => {
    it('shows count when degradedCount > 1 and assigns deterministic pinnedRank', () => {
      const single = adaptSpeakerDegradedEntry(true, mockT, vi.fn(), vi.fn(), 1);
      const multiple = adaptSpeakerDegradedEntry(true, mockT, vi.fn(), vi.fn(), 4);
      const onboarding = adaptOnboardingEntry(false, true, mockT, mockActionRegistry);
      const update = adaptUpdateEntry(
        'available',
        { version: '1.2.0', currentVersion: '1.1.0', body: 'Notes' } as any,
        0,
        true,
        mockT,
        mockActionRegistry
      );

      expect(multiple?.body).toContain('4 tasks');
      expect(single?.pinnedRank).toBe(1);
      expect(update?.pinnedRank).toBe(3);
      expect(onboarding?.pinnedRank).toBe(4);
    });
  });

  describe('adaptUpdateEntry', () => {
    it('adapts available update with default description and flags hasReleaseNotes without inline summary', () => {
      const registry = {
        ...mockActionRegistry,
        getUpdateTaskActions: vi.fn(() => ({ row: [], close: undefined })),
      };
      const entry = adaptUpdateEntry(
        'available',
        {
          version: '1.2.0',
          currentVersion: '1.1.0',
          body: '## Changes\n- **desktop:** New notification collapse\n- Performance fixes',
          date: '2026-10-08',
        } as any,
        0,
        true,
        mockT,
        registry
      );

      expect(entry).not.toBeNull();
      expect(entry?.body).toBe('settings.update_desc_default');
      expect(entry?.bodyClassName).toBeUndefined();
      expect(entry?.detail).toBeUndefined();
      expect(registry.getUpdateTaskActions).toHaveBeenCalledWith(
        expect.objectContaining({ hasReleaseNotes: true })
      );
    });

    it('reports byte progress, indeterminate verifying state, and warning badge on apply failure', () => {
      const registry = {
        ...mockActionRegistry,
        getUpdateTaskActions: vi.fn(() => ({ row: [], close: undefined })),
      };
      const update = { version: '1.2.0', currentVersion: '1.1.0', body: null, date: null } as any;

      const downloading = adaptUpdateEntry('downloading', update, 50, true, mockT, registry, {
        downloadedBytes: 5 * 1024 * 1024,
        totalBytes: 10 * 1024 * 1024,
      });
      expect(downloading?.progress).toBe(50);
      expect(downloading?.progressIndeterminate).toBe(false);
      expect(downloading?.progressLabel).toBe('5.0 MB / 10.0 MB (50%)');

      const verifying = adaptUpdateEntry('downloading', update, 100, true, mockT, registry, {
        isVerifying: true,
      });
      expect(verifying?.progressIndeterminate).toBe(true);
      expect(verifying?.progressLabel).toBe('Verifying package...');

      const failedApply = adaptUpdateEntry('downloaded', update, 100, true, mockT, registry, {
        lastApplyError: 'Permission denied',
      });
      expect(failedApply?.tone).toBe('warning');
      expect(failedApply?.detail).toBe('Previous install attempt failed: Permission denied');
      const { container } = render(<div>{failedApply?.support}</div>);
      expect(container.querySelector('.update-status.warning')).not.toBeNull();
      expect(container.querySelector('.update-status.success')).toBeNull();
    });
  });
});
