import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { applyImportBackup, backupService } from '../../services/backupService';
import { useSyncStatusStore } from '../../stores/syncStatusStore';
import { DISABLED_SYNC_STATUS, type SyncStatusSnapshot } from '../../types/sync';
import { BackupSettingsSection } from '../settings/backup/BackupSettingsSection';

const testContext = vi.hoisted(() => ({
  alert: vi.fn().mockResolvedValue(undefined),
  confirm: vi.fn().mockResolvedValue(true),
  prompt: vi.fn().mockResolvedValue(null),
  showError: vi.fn().mockResolvedValue(undefined),
  createVault: vi.fn(),
  previewJoin: vi.fn(),
  joinVault: vi.fn(),
  listLegacy: vi.fn(),
  unlock: vi.fn(),
  unlockRecovery: vi.fn(),
  getSetting: vi.fn().mockResolvedValue(null),
  setSetting: vi.fn().mockResolvedValue(undefined),
  refreshStatus: vi.fn().mockResolvedValue(null),
  transcriptState: { isRecording: false },
  batchState: { queueItems: [], isQueueProcessing: false },
}));

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) => {
      const value = String(options?.defaultValue ?? key);
      return value.replace(/{{(\w+)}}/g, (_match, token: string) => String(options?.[token] ?? ''));
    },
  }),
}));

vi.mock('../Dropdown', () => ({
  Dropdown: ({ id, value, onChange, options, disabled }: any) => (
    <select
      id={id}
      value={value}
      onChange={(event) => onChange(event.target.value)}
      disabled={disabled}
    >
      {options.map((option: any) => (
        <option key={option.value} value={option.value}>
          {option.label}
        </option>
      ))}
    </select>
  ),
}));

vi.mock('../../stores/dialogStore', () => ({
  useDialogStore: (selector: any) =>
    selector({
      alert: testContext.alert,
      confirm: testContext.confirm,
      prompt: testContext.prompt,
      showError: testContext.showError,
    }),
}));

vi.mock('../../stores/transcriptRuntimeStore', () => ({
  useTranscriptRuntimeStore: (selector: any) => selector(testContext.transcriptState),
}));

vi.mock('../../stores/batchQueueStore', () => ({
  useBatchQueueStore: (selector: any) => selector(testContext.batchState),
}));

vi.mock('../../services/storageService', () => ({
  STORE_KEY_BACKUP_WEBDAV: 'sona-backup-webdav',
  settingsStore: {
    get: (...args: unknown[]) => testContext.getSetting(...args),
    set: (...args: unknown[]) => testContext.setSetting(...args),
  },
}));

vi.mock('../../services/syncRuntimeService', () => ({
  syncRuntimeService: {
    refreshStatus: (...args: unknown[]) => testContext.refreshStatus(...args),
    notifySyncResultApplied: vi.fn().mockResolvedValue(undefined),
    requestSync: vi.fn(),
  },
}));

vi.mock('../../services/tauri/platform/dialog', () => ({
  saveDialog: vi.fn().mockResolvedValue(null),
}));

vi.mock('../../services/tauri/platform/fs', () => ({
  writeFile: vi.fn().mockResolvedValue(undefined),
}));

vi.mock('../../services/backupService', () => ({
  applyImportBackup: vi.fn().mockResolvedValue(undefined),
  disposePreparedImport: vi.fn().mockResolvedValue(undefined),
  backupService: {
    exportBackup: vi.fn().mockResolvedValue(null),
    pickImportArchivePath: vi.fn().mockResolvedValue(null),
    prepareImportBackup: vi.fn().mockResolvedValue(null),
  },
}));

vi.mock('../../services/transcriptSnapshotService', () => ({
  transcriptSnapshotService: {
    buildDiff: vi.fn().mockResolvedValue({ rows: [], changedCount: 0 }),
  },
}));

vi.mock('../../services/tauri/sync', () => ({
  changeSyncMasterPassword: vi.fn().mockResolvedValue(undefined),
  changeSyncPreset: vi.fn(),
  createSyncVault: (...args: unknown[]) => testContext.createVault(...args),
  createSyncPairingBundle: vi.fn(),
  disconnectSyncVault: vi.fn(),
  discoverSyncVaults: vi.fn().mockResolvedValue([]),
  discoverWebDavSyncVaults: vi.fn().mockResolvedValue([]),
  getSyncPairingInfo: vi.fn().mockResolvedValue(null),
  generateSyncRecoveryKey: vi.fn().mockResolvedValue('recovery-key'),
  getSyncConflict: vi.fn(),
  hasSavedProviderCredential: vi.fn().mockResolvedValue(false),
  joinSyncVault: (...args: unknown[]) => testContext.joinVault(...args),
  joinSyncWithPairingToken: vi.fn(),
  listLegacyRemoteBackups: (...args: unknown[]) => testContext.listLegacy(...args),
  listSyncConflicts: vi.fn().mockResolvedValue([]),
  lockSyncVault: vi.fn(),
  prepareLegacyRemoteBackupImport: vi.fn(),
  previewSyncJoin: (...args: unknown[]) => testContext.previewJoin(...args),
  resolveSyncConflict: vi.fn(),
  runSyncNow: vi.fn(),
  setSyncPaused: vi.fn(),
  testSyncProvider: vi.fn().mockResolvedValue({ id: 'webdav', displayName: 'WebDAV' }),
  testWebDavSyncProvider: vi.fn().mockResolvedValue({ id: 'webdav', displayName: 'WebDAV' }),
  unlockSyncVault: (...args: unknown[]) => testContext.unlock(...args),
  unlockSyncVaultWithRecovery: (...args: unknown[]) => testContext.unlockRecovery(...args),
  updateSyncScope: vi.fn(),
  upgradeRemoteSyncVault: vi.fn(),
}));

function status(patch: Partial<SyncStatusSnapshot>): SyncStatusSnapshot {
  return {
    ...DISABLED_SYNC_STATUS,
    state: 'idle',
    providerId: 'webdav',
    vaultId: 'vault-1',
    preset: 'standard',
    ...patch,
  };
}

function setStatus(snapshot: SyncStatusSnapshot): void {
  useSyncStatusStore.setState({
    snapshot,
    isLoaded: true,
    lastRunResult: null,
  });
}

describe('Sync & Recovery settings', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    testContext.confirm.mockResolvedValue(true);
    testContext.prompt.mockResolvedValue(null);
    vi.mocked(backupService.pickImportArchivePath).mockResolvedValue(null);
    vi.mocked(backupService.prepareImportBackup).mockResolvedValue(null);
    testContext.getSetting.mockResolvedValue(null);
    testContext.listLegacy.mockResolvedValue({ entries: [], credentialsMigrated: false });
    testContext.transcriptState.isRecording = false;
    testContext.batchState.queueItems = [];
    setStatus(DISABLED_SYNC_STATUS);
  });

  it('replaces the archive upload UI with unified sync setup', () => {
    render(<BackupSettingsSection />);

    screen.getByText('Sync & Recovery');
    screen.getByLabelText('Server URL');
    screen.getByLabelText('Username');
    screen.getByLabelText('Password');
    screen.getByRole('button', { name: 'Connect & Check Storage' });

    fireEvent.click(screen.getByRole('button', { name: 'Configure manually' }));
    screen.getByLabelText('Master password');
    screen.getByRole('button', { name: 'Create Vault & Sync' });
    expect(screen.queryByRole('button', { name: 'Upload Backup' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Refresh Cloud Backups' })).toBeNull();
  });

  it('allows joining an explicit remote vault via join mode', async () => {
    testContext.previewJoin.mockResolvedValue({
      vaultId: 'vault-remote',
      localOperationCount: 4,
      remoteOperationCount: 8,
      projectedConflictCount: 0,
    });
    testContext.joinVault.mockResolvedValue({
      pulledSegmentCount: 1,
      pulledCheckpointCount: 0,
      pushedSegmentCount: 1,
      appliedOperationCount: 12,
      publishedOperationCount: 7,
      conflictCount: 2,
      checkpointPublished: false,
    });
    render(<BackupSettingsSection />);

    fireEvent.change(screen.getByLabelText('Server URL'), {
      target: { value: 'https://dav.example.com' },
    });
    fireEvent.change(screen.getByLabelText('Username'), { target: { value: 'sona' } });
    fireEvent.change(screen.getByLabelText('Password'), { target: { value: 'provider-secret' } });
    fireEvent.click(screen.getByRole('button', { name: 'Configure manually' }));
    fireEvent.click(screen.getByRole('button', { name: /Join existing vault/i }));
    fireEvent.change(screen.getByLabelText('Master password'), { target: { value: 'x' } });

    // Open advanced options and enter Vault ID
    fireEvent.click(screen.getByRole('button', { name: /Advanced Settings|高级设置/i }));
    fireEvent.change(screen.getByLabelText('Vault ID'), { target: { value: 'vault-remote' } });

    fireEvent.click(screen.getByRole('button', { name: 'Preview & Join Vault' }));

    const confirmMergeBtn = await screen.findByRole('button', { name: 'Confirm & Merge Sync' });
    fireEvent.click(confirmMergeBtn);

    await waitFor(() =>
      expect(testContext.joinVault).toHaveBeenCalledWith(
        expect.objectContaining({
          vaultId: 'vault-remote',
          masterPassword: 'x',
        })
      )
    );
  });

  it('shows only unlock controls while the vault is locked', async () => {
    testContext.unlock.mockResolvedValue(status({ state: 'idle' }));
    setStatus(status({ state: 'locked' }));
    render(<BackupSettingsSection />);

    screen.getByText('Sync vault locked');
    expect(screen.queryByRole('button', { name: 'Sync now' })).toBeNull();
    fireEvent.change(screen.getByLabelText('WebDAV password'), {
      target: { value: 'provider-secret' },
    });
    fireEvent.change(screen.getByLabelText('Master password'), { target: { value: 'x' } });
    fireEvent.click(screen.getByRole('button', { name: 'Unlock' }));

    await waitFor(() =>
      expect(testContext.unlock).toHaveBeenCalledWith({
        providerPassword: 'provider-secret',
        masterPassword: 'x',
      })
    );
  });

  it('renders sync status and quick actions cleanly', () => {
    setStatus(
      status({
        pendingOperationCount: 4,
        conflictCount: 2,
        lastSuccessAtMs: 1_750_000_000_000,
      })
    );
    render(<BackupSettingsSection />);

    screen.getByRole('button', { name: 'Sync now' });
    screen.getByRole('button', { name: 'Pause' });
    screen.getByText('Pending upload');
    screen.getByText('4');
    expect(screen.queryByText('Advanced recovery')).toBeNull();
  });

  it('picks import archive once and reuses archivePath on password-protected retry', async () => {
    const preparedImport = {
      manifest: {
        schemaVersion: 5,
        hasCredentials: true,
        counts: {
          tags: 1,
          historyItems: 2,
          transcriptFiles: 2,
          summaryFiles: 1,
          automationRules: 0,
          automationProcessedEntries: 0,
          analyticsFiles: 0,
          credentials: 1,
        },
      },
      stagingDir: 'C:\\staging\\import-1',
    };
    vi.mocked(backupService.pickImportArchivePath).mockResolvedValueOnce(
      'C:\\backups\\encrypted.sonabak'
    );
    vi.mocked(backupService.prepareImportBackup)
      .mockRejectedValueOnce(new Error('Backup archive is encrypted and requires a password'))
      .mockResolvedValueOnce(preparedImport as never);
    testContext.prompt.mockResolvedValueOnce('archive-password');

    render(<BackupSettingsSection />);
    fireEvent.click(screen.getByRole('button', { name: /Offline Encrypted Backup Archive/i }));
    fireEvent.click(screen.getByRole('button', { name: 'Import Backup' }));

    await waitFor(() => expect(applyImportBackup).toHaveBeenCalledWith(preparedImport));
    expect(backupService.pickImportArchivePath).toHaveBeenCalledTimes(1);
    expect(testContext.prompt).toHaveBeenCalledTimes(1);
    expect(backupService.prepareImportBackup).toHaveBeenNthCalledWith(1, {
      archivePath: 'C:\\backups\\encrypted.sonabak',
    });
    expect(backupService.prepareImportBackup).toHaveBeenNthCalledWith(2, {
      archivePath: 'C:\\backups\\encrypted.sonabak',
      password: 'archive-password',
    });
  });
});
