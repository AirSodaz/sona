import React from 'react';
import { useTranslation } from 'react-i18next';
import { syncRuntimeService } from '../../../services/syncRuntimeService';
import { saveDialog } from '../../../services/tauri/platform/dialog';
import { writeFile } from '../../../services/tauri/platform/fs';
import {
  changeSyncMasterPassword,
  changeSyncPreset,
  createSyncPairingBundle,
  createSyncVault,
  disconnectSyncVault,
  discoverSyncVaults,
  generateSyncRecoveryKey,
  hasSavedProviderCredential,
  joinSyncVault,
  joinSyncWithPairingToken,
  listSyncActivityLogs,
  listSyncDevices,
  lockSyncVault,
  previewSyncJoin,
  removeSyncDevice,
  renameCurrentSyncDevice,
  setSyncPaused,
  testSyncProvider,
  unlockSyncVault,
  unlockSyncVaultWithRecovery,
  updateSyncProviderConfig,
  updateSyncScope,
  upgradeCurrentSyncVault,
  upgradeRemoteSyncVault,
} from '../../../services/tauri/sync';
import { useDialogStore } from '../../../stores/dialogStore';
import { useSyncStatusStore } from '../../../stores/syncStatusStore';
import type {
  AnySyncProviderConfig,
  PairingBundle,
  SyncActivityEntry,
  SyncCreatePairingBundleRequest,
  SyncCreateRequest,
  SyncCreateResult,
  SyncDeviceRecord,
  SyncJoinPreview,
  SyncJoinRequest,
  SyncJoinWithPairingTokenRequest,
  SyncPresetV1,
  SyncPreviewJoinRequest,
  SyncProviderDescriptor,
  SyncRunResult,
  SyncScopeConfig,
  SyncUnlockRecoveryRequest,
  SyncUnlockRequest,
  SyncUpgradeVaultRequest,
} from '../../../types/sync';
import { isPresetShrink } from './syncPreset';

interface UseSyncControllerOptions {
  confirmPresetShrink?: boolean;
}

function isV2UpgradeRequiredError(error: unknown): boolean {
  const message =
    error instanceof Error ? error.message.toLowerCase() : String(error).toLowerCase();
  return (
    message.includes('vault version 2') ||
    message.includes('protocol version 2') ||
    message.includes('legacy protocol version') ||
    message.includes('upgrade remote vault') ||
    message.includes('must be upgraded to version')
  );
}

export function useSyncController(options: UseSyncControllerOptions = {}) {
  const { confirmPresetShrink = true } = options;
  const { t } = useTranslation();
  const alert = useDialogStore((state) => state.alert);
  const confirm = useDialogStore((state) => state.confirm);
  const showError = useDialogStore((state) => state.showError);
  const status = useSyncStatusStore((state) => state.snapshot);
  const isStatusLoaded = useSyncStatusStore((state) => state.isLoaded);
  const lastRunResult = useSyncStatusStore((state) => state.lastRunResult);
  const setStatus = useSyncStatusStore((state) => state.setSnapshot);
  const setLastRunResult = useSyncStatusStore((state) => state.setLastRunResult);
  const [busyAction, setBusyAction] = React.useState<string | null>(null);
  const [recoveryKey, setRecoveryKey] = React.useState<string | null>(null);
  const [requireRecoveryBackupConfirm, setRequireRecoveryBackupConfirm] = React.useState(false);
  const [devices, setDevices] = React.useState<SyncDeviceRecord[]>([]);
  const [activityLogs, setActivityLogs] = React.useState<SyncActivityEntry[]>([]);

  const reportError = React.useCallback(
    (action: string, cause: unknown) =>
      showError({
        code: `sync.${action}_failed`,
        messageKey: 'errors.sync.operation_failed',
        cause,
        titleKey: 'settings.sync.error_title',
      }),
    [showError]
  );

  const runReturningAction = React.useCallback(
    async <T>(action: string, task: () => Promise<T>): Promise<T> => {
      setBusyAction(action);
      try {
        return await task();
      } catch (error) {
        if (
          !((action === 'preview_join' || action === 'join') && isV2UpgradeRequiredError(error))
        ) {
          await reportError(action, error);
        }
        throw error;
      } finally {
        setBusyAction(null);
      }
    },
    [reportError]
  );

  const runAction = React.useCallback(
    async (action: string, task: () => Promise<void>): Promise<void> => {
      try {
        await runReturningAction(action, task);
      } catch {
        // Error dialog is shown by runReturningAction.
      }
    },
    [runReturningAction]
  );

  const handleTestProvider = (provider: AnySyncProviderConfig): Promise<SyncProviderDescriptor> =>
    runReturningAction('test_provider', async () => {
      const descriptor = await testSyncProvider(provider);
      await alert(
        t('settings.sync.provider_ready', {
          defaultValue: '{{provider}} is ready for sync.',
          provider: descriptor.displayName,
        }),
        { variant: 'success' }
      );
      return descriptor;
    });

  const handleCreate = (request: SyncCreateRequest): Promise<SyncCreateResult> =>
    runReturningAction('create', async () => {
      const result = await createSyncVault(request);
      setStatus(result.status);
      setRecoveryKey(result.recoveryKey);
      setRequireRecoveryBackupConfirm(Boolean(result.recoveryKey));
      await syncRuntimeService.refreshStatus();
      return result;
    });

  const handlePreviewJoin = (request: SyncPreviewJoinRequest): Promise<SyncJoinPreview> =>
    runReturningAction('preview_join', () => previewSyncJoin(request));

  const handleJoin = (request: SyncJoinRequest): Promise<SyncRunResult> =>
    runReturningAction('join', async () => {
      const result = await joinSyncVault(request);
      setLastRunResult(result);
      await syncRuntimeService.notifySyncResultApplied(result);
      await syncRuntimeService.refreshStatus();
      return result;
    });

  const handleJoinWithPairingToken = (
    request: SyncJoinWithPairingTokenRequest
  ): Promise<SyncRunResult> =>
    runReturningAction('pairing_join', async () => {
      const result = await joinSyncWithPairingToken(request);
      setLastRunResult(result);
      await syncRuntimeService.notifySyncResultApplied(result);
      await syncRuntimeService.refreshStatus();
      return result;
    });

  const handleUpgradeRemoteVault = (request: SyncUpgradeVaultRequest): Promise<SyncPresetV1> =>
    runReturningAction('upgrade_vault', async () => {
      const preset = await upgradeRemoteSyncVault(request);
      await alert(
        t('settings.sync.vault_upgraded', {
          defaultValue: 'Remote vault upgraded to the latest sync protocol cleanly.',
        }),
        { variant: 'success' }
      );
      return preset;
    });

  const handleUpgradeCurrentVault = (
    masterPassword: string,
    providerPassword?: string
  ): Promise<void> =>
    runAction('upgrade_vault', async () => {
      setStatus(await upgradeCurrentSyncVault(masterPassword, providerPassword));
      await syncRuntimeService.refreshStatus();
      await alert(
        t('settings.sync.vault_upgraded', {
          defaultValue: 'Remote vault upgraded to the latest sync protocol cleanly.',
        }),
        { variant: 'success' }
      );
      syncRuntimeService.requestSync(0, 'manual');
    });

  const handleCreatePairingBundle = (
    request: SyncCreatePairingBundleRequest
  ): Promise<PairingBundle> =>
    runReturningAction('create_pairing', () => createSyncPairingBundle(request));

  const handleUnlock = (request: SyncUnlockRequest): Promise<void> =>
    runAction('unlock', async () => {
      try {
        setStatus(await unlockSyncVault(request));
        syncRuntimeService.requestSync(0);
      } catch (error) {
        await syncRuntimeService.refreshStatus();
        throw error;
      }
    });

  const handleUnlockWithRecovery = (request: SyncUnlockRecoveryRequest): Promise<void> =>
    runAction('unlock', async () => {
      try {
        setStatus(await unlockSyncVaultWithRecovery(request));
        syncRuntimeService.requestSync(0);
      } catch (error) {
        await syncRuntimeService.refreshStatus();
        throw error;
      }
    });

  const refreshActivityLogs = React.useCallback(async () => {
    try {
      if (typeof listSyncActivityLogs === 'function') {
        setActivityLogs(await listSyncActivityLogs(30));
      }
    } catch {
      // Best-effort diagnostics refresh
    }
  }, []);

  const refreshDevices = React.useCallback(async () => {
    try {
      if (typeof listSyncDevices === 'function') {
        setDevices(await listSyncDevices());
      }
    } catch {
      // Vault might be locked or offline
    }
  }, []);

  const handleRunNow = (): Promise<void> =>
    runAction('run', async () => {
      await syncRuntimeService.runNowManual();
      await refreshActivityLogs();
    });

  const handleUpdateProviderConfig = (provider: AnySyncProviderConfig): Promise<void> =>
    runAction('update_provider', async () => {
      await updateSyncProviderConfig(provider);
      await syncRuntimeService.refreshStatus();
      await alert(
        t('settings.sync.provider_updated', {
          defaultValue: 'Storage configuration updated successfully.',
        }),
        { variant: 'success' }
      );
    });

  const handleRenameDevice = (displayName: string): Promise<void> =>
    runAction('rename_device', async () => {
      const updated = await renameCurrentSyncDevice(displayName);
      setDevices((prev) =>
        prev.length > 0
          ? prev.map((d) => (d.deviceId === updated.deviceId ? updated : d))
          : [updated]
      );
    });

  const handleRemoveDevice = async (deviceId: string, deviceName: string): Promise<void> => {
    const accepted = await confirm(
      t('settings.sync.remove_device_confirm', {
        defaultValue:
          'Remove "{{name}}" from the device list? This hides the device entry without deleting synced data. If this device was lost, also change your master password and storage password.',
        name: deviceName,
      }),
      {
        title: t('settings.sync.remove_device_title', { defaultValue: 'Remove Device' }),
        confirmLabel: t('common.remove', { defaultValue: 'Remove' }),
        cancelLabel: t('common.cancel', { defaultValue: 'Cancel' }),
      }
    );
    if (!accepted) return;
    await runAction('remove_device', async () => {
      await removeSyncDevice(deviceId);
      setDevices((prev) => prev.filter((d) => d.deviceId !== deviceId));
    });
  };

  const handleSetPaused = (paused: boolean): Promise<void> =>
    runAction(paused ? 'pause' : 'resume', async () => {
      setStatus(await setSyncPaused(paused));
      if (!paused) {
        syncRuntimeService.requestSync(0);
      }
    });

  const handleLock = (): Promise<void> =>
    runAction('lock', async () => {
      setStatus(await lockSyncVault());
    });

  const handleUpdateScope = (scope: SyncScopeConfig): Promise<void> =>
    runReturningAction('update_scope', async () => {
      setStatus(await updateSyncScope(scope));
      await syncRuntimeService.notifySyncResultApplied();
      syncRuntimeService.requestSync(0, 'manual');
    });

  const handleChangePreset = async (preset: SyncPresetV1): Promise<void> => {
    const current = status.preset;
    let confirmShrink = !confirmPresetShrink;
    if (confirmPresetShrink && current && isPresetShrink(current, preset)) {
      confirmShrink = await confirm(
        t('settings.sync.shrink_confirm', {
          defaultValue:
            'Shrinking the preset publishes tombstones for data that leaves sync. Continue?',
        }),
        {
          title: t('settings.sync.shrink_title', { defaultValue: 'Shrink sync preset' }),
          confirmLabel: t('common.apply', { defaultValue: 'Apply' }),
          cancelLabel: t('common.cancel'),
        }
      );
      if (!confirmShrink) {
        return;
      }
    }
    await runReturningAction('change_preset', async () => {
      setStatus(await changeSyncPreset(preset, confirmShrink));
      await syncRuntimeService.notifySyncResultApplied();
      syncRuntimeService.requestSync(0, 'manual');
    });
  };

  const handleChangeMasterPassword = (
    currentMasterPassword: string,
    nextMasterPassword: string
  ): Promise<void> =>
    runAction('change_password', async () => {
      await changeSyncMasterPassword({ currentMasterPassword, nextMasterPassword });
      await alert(
        t('settings.sync.password_changed', { defaultValue: 'Master password changed.' }),
        { variant: 'success' }
      );
    });

  const handleGenerateRecoveryKey = (): Promise<void> =>
    runAction('generate_recovery_key', async () => {
      setRecoveryKey(await generateSyncRecoveryKey());
    });

  const handleCopyRecoveryKey = async (): Promise<void> => {
    if (recoveryKey && navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(recoveryKey);
    }
  };

  const handleExportRecoveryKey = (): Promise<void> =>
    runAction('export_recovery_key', async () => {
      if (!recoveryKey) {
        return;
      }
      const outputPath = await saveDialog({
        defaultPath: `sona-recovery-${status.vaultId ?? 'vault'}.txt`,
        filters: [{ name: 'Text', extensions: ['txt'] }],
      });
      if (!outputPath) {
        return;
      }
      await writeFile(outputPath, new TextEncoder().encode(`${recoveryKey}\n`));
    });

  const handleDisconnect = async (): Promise<void> => {
    const accepted = await confirm(
      t('settings.sync.disconnect_confirm', {
        defaultValue: 'Disconnect this device from the sync vault?',
      }),
      {
        title: t('settings.sync.disconnect_title', { defaultValue: 'Disconnect this device' }),
        confirmLabel: t('settings.sync.disconnect_action', { defaultValue: 'Disconnect' }),
        cancelLabel: t('common.cancel'),
      }
    );
    if (!accepted) {
      return;
    }
    await runAction('disconnect', async () => {
      setStatus(await disconnectSyncVault());
      setRecoveryKey(null);
    });
  };

  return {
    status,
    isStatusLoaded,
    lastRunResult,
    busyAction,
    recoveryKey,
    requireRecoveryBackupConfirm,
    acknowledgeRecoveryBackup: () => setRequireRecoveryBackupConfirm(false),
    devices,
    activityLogs,
    refreshDevices,
    refreshActivityLogs,
    clearRecoveryKey: () => {
      setRecoveryKey(null);
      setRequireRecoveryBackupConfirm(false);
    },
    handleTestProvider,
    handleCreate,
    handlePreviewJoin,
    handleJoin,
    handleJoinWithPairingToken,
    handleUpgradeRemoteVault,
    handleUpgradeCurrentVault,
    handleCreatePairingBundle,
    handleUnlock,
    handleUnlockWithRecovery,
    handleRunNow,
    handleUpdateProviderConfig,
    handleRenameDevice,
    handleRemoveDevice,
    handleSetPaused,
    handleLock,
    handleUpdateScope,
    handleChangePreset,
    handleChangeMasterPassword,
    handleGenerateRecoveryKey,
    handleCopyRecoveryKey,
    handleExportRecoveryKey,
    handleDisconnect,
    discoverSyncVaults,
    hasSavedProviderCredential,
  };
}
