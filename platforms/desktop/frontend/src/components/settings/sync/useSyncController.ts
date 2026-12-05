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
  lockSyncVault,
  previewSyncJoin,
  runSyncNow,
  setSyncPaused,
  testSyncProvider,
  unlockSyncVault,
  unlockSyncVaultWithRecovery,
  updateSyncScope,
  upgradeRemoteSyncVault,
} from '../../../services/tauri/sync';
import { useDialogStore } from '../../../stores/dialogStore';
import { useSyncStatusStore } from '../../../stores/syncStatusStore';
import type {
  AnySyncProviderConfig,
  PairingBundle,
  SyncCreatePairingBundleRequest,
  SyncCreateRequest,
  SyncCreateResult,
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

export function useSyncController(options: UseSyncControllerOptions = {}) {
  const { confirmPresetShrink = true } = options;
  const { t } = useTranslation();
  const alert = useDialogStore((state) => state.alert);
  const confirm = useDialogStore((state) => state.confirm);
  const showError = useDialogStore((state) => state.showError);
  const status = useSyncStatusStore((state) => state.snapshot);
  const isStatusLoaded = useSyncStatusStore((state) => state.isLoaded);
  const setStatus = useSyncStatusStore((state) => state.setSnapshot);
  const setLastRunResult = useSyncStatusStore((state) => state.setLastRunResult);
  const [busyAction, setBusyAction] = React.useState<string | null>(null);
  const [recoveryKey, setRecoveryKey] = React.useState<string | null>(null);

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
        await reportError(action, error);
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
      await syncRuntimeService.refreshStatus();
      return result;
    });

  const handlePreviewJoin = (request: SyncPreviewJoinRequest): Promise<SyncJoinPreview> =>
    runReturningAction('preview_join', () => previewSyncJoin(request));

  const handleJoin = (request: SyncJoinRequest): Promise<SyncRunResult> =>
    runReturningAction('join', async () => {
      const result = await joinSyncVault(request);
      setLastRunResult(result);
      await syncRuntimeService.refreshStatus();
      return result;
    });

  const handleJoinWithPairingToken = (
    request: SyncJoinWithPairingTokenRequest
  ): Promise<SyncRunResult> =>
    runReturningAction('pairing_join', async () => {
      const result = await joinSyncWithPairingToken(request);
      setLastRunResult(result);
      await syncRuntimeService.refreshStatus();
      return result;
    });

  const handleUpgradeRemoteVault = (request: SyncUpgradeVaultRequest): Promise<SyncPresetV1> =>
    runReturningAction('upgrade_vault', async () => {
      const preset = await upgradeRemoteSyncVault(request);
      await alert(
        t('settings.sync.vault_upgraded', {
          defaultValue: 'Remote vault upgraded to protocol v3 cleanly.',
        }),
        { variant: 'success' }
      );
      return preset;
    });

  const handleCreatePairingBundle = (
    request: SyncCreatePairingBundleRequest
  ): Promise<PairingBundle> =>
    runReturningAction('create_pairing', () => createSyncPairingBundle(request));

  const handleUnlock = (request: SyncUnlockRequest): Promise<void> =>
    runAction('unlock', async () => {
      setStatus(await unlockSyncVault(request));
      syncRuntimeService.requestSync(0);
    });

  const handleUnlockWithRecovery = (request: SyncUnlockRecoveryRequest): Promise<void> =>
    runAction('unlock', async () => {
      setStatus(await unlockSyncVaultWithRecovery(request));
      syncRuntimeService.requestSync(0);
    });

  const handleRunNow = (): Promise<void> =>
    runAction('run', async () => {
      setLastRunResult(await runSyncNow());
      await syncRuntimeService.refreshStatus();
    });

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
    runAction('update_scope', async () => {
      setStatus(await updateSyncScope(scope));
      syncRuntimeService.requestSync(0);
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
    await runAction('change_preset', async () => {
      setStatus(await changeSyncPreset(preset, confirmShrink));
      syncRuntimeService.requestSync(0);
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
    busyAction,
    recoveryKey,
    clearRecoveryKey: () => setRecoveryKey(null),
    handleTestProvider,
    handleCreate,
    handlePreviewJoin,
    handleJoin,
    handleJoinWithPairingToken,
    handleUpgradeRemoteVault,
    handleCreatePairingBundle,
    handleUnlock,
    handleUnlockWithRecovery,
    handleRunNow,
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
