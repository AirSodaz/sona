import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { getSyncConflict, listSyncConflicts } from '../../../../services/tauri/sync';
import type { SyncConflictDetail, SyncConflictSummary } from '../../../../types/sync';
import { SyncConflictCenter } from '../SyncConflictCenter';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) => {
      const value = String(options?.defaultValue ?? key);
      return value.replace(/{{(\w+)}}/g, (_match, token: string) => String(options?.[token] ?? ''));
    },
    i18n: { language: 'en' },
  }),
}));

vi.mock('../../../../services/tauri/sync', () => ({
  listSyncConflicts: vi.fn(),
  getSyncConflict: vi.fn(),
  resolveSyncConflict: vi.fn().mockResolvedValue(undefined),
}));

vi.mock('../../../../services/syncRuntimeService', () => ({
  syncRuntimeService: {
    notifySyncResultApplied: vi.fn().mockResolvedValue(undefined),
    refreshStatus: vi.fn().mockResolvedValue(undefined),
    requestSync: vi.fn(),
  },
}));

vi.mock('../../../../services/transcriptSnapshotService', () => ({
  transcriptSnapshotService: {
    buildDiff: vi.fn().mockResolvedValue({ rows: [] }),
  },
}));

const mockShowError = vi.fn();
const mockConfirm = vi.fn().mockResolvedValue(true);

vi.mock('../../../../stores/dialogStore', () => ({
  useDialogStore: (
    selector: (state: { showError: () => void; confirm: () => Promise<boolean> }) => unknown
  ) =>
    selector({
      showError: mockShowError,
      confirm: mockConfirm,
    }),
}));

function makeSummary(conflictId: string, entityTitle: string): SyncConflictSummary {
  return {
    conflictId,
    kind: 'concurrent_write',
    entity: { kind: 'project', id: `entity-${conflictId}` },
    entityTitle,
    field: 'name',
    createdAtMs: 1_000,
  };
}

function makeDetail(
  summary: SyncConflictSummary,
  currentVal: string,
  conflictingVal: string
): SyncConflictDetail {
  const op = (val: string) => ({
    operationId: `op-${val}`,
    sourceDeviceId: 'dev-a',
    sourceSequence: 1,
    causalContext: { observedSequences: {} },
    version: {
      clock: { physical_ms: 1_000, logical: 0 },
      deviceId: 'dev-a',
      operationId: `op-${val}`,
    },
    entity: summary.entity,
    kind: { kind: 'set_field' as const, field: 'name', value: val },
  });
  return {
    summary,
    current: op(currentVal),
    conflicting: op(conflictingVal),
    currentDeviceName: 'Desktop A',
    conflictingDeviceName: 'Phone B',
  };
}

describe('SyncConflictCenter', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('ignores stale getSyncConflict responses when conflicts clear before resolution', async () => {
    const s1 = makeSummary('c1', 'Conflict One');
    vi.mocked(listSyncConflicts).mockResolvedValue([s1]);

    let resolveFirst!: (value: SyncConflictDetail) => void;
    vi.mocked(getSyncConflict).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveFirst = resolve;
        })
    );

    const { rerender } = render(<SyncConflictCenter conflictCount={1} disabled={false} />);

    fireEvent.click(screen.getByRole('button', { name: /Conflict Center/i }));

    await waitFor(() => {
      expect(getSyncConflict).toHaveBeenCalledWith('c1');
    });

    rerender(<SyncConflictCenter conflictCount={0} disabled={false} />);
    await waitFor(() => {
      expect(screen.getByText('No unresolved conflicts. All data is in sync.')).toBeDefined();
    });

    // Resolving the slow in-flight getSyncConflict afterwards must not resurrect stale details.
    await act(async () => {
      resolveFirst(makeDetail(s1, 'Stale One', 'Remote Stale One'));
    });

    expect(screen.getByText('No unresolved conflicts. All data is in sync.')).toBeDefined();
    expect(screen.queryByText(/"Stale One"/)).toBeNull();
  });
});
