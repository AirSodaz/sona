import { Archive, ShieldCheck } from 'lucide-react';
import React from 'react';
import { useTranslation } from 'react-i18next';
import { syncRuntimeService } from '../../../services/syncRuntimeService';
import { SettingsSection } from '../SettingsLayout';
import { SyncConflictCenter } from '../sync/SyncConflictCenter';
import { SyncConnectedPanel } from '../sync/SyncConnectedPanel';
import { SyncSetupPanel } from '../sync/SyncSetupPanel';
import { useSyncController } from '../sync/useSyncController';
import '../sync/SyncSettings.css';
import { BackupArchiveActions } from './BackupArchiveActions';
import { useBackupSettingsController } from './useBackupSettingsController';

interface BackupSettingsSectionProps {
  isVisible?: boolean;
  isPrewarming?: boolean;
}

export function BackupSettingsSection({
  isVisible = true,
  isPrewarming = false,
}: BackupSettingsSectionProps): React.JSX.Element {
  const { t } = useTranslation();
  const sync = useSyncController({ confirmPresetShrink: true });
  const backup = useBackupSettingsController();
  const [showLocalBackup, setShowLocalBackup] = React.useState(false);

  React.useEffect(() => {
    if (isVisible || isPrewarming) {
      void syncRuntimeService.refreshStatus();
    }
  }, [isPrewarming, isVisible]);

  const sectionDescription =
    sync.status.state === 'disabled'
      ? t('settings.sync.description_disabled', {
          defaultValue: 'Encrypted multi-device sync is off for this data directory.',
        })
      : t('settings.sync.description_enabled', {
          defaultValue:
            'End-to-end encrypted incremental sync. Audio and device-local settings stay local.',
        });

  return (
    <SettingsSection
      title={t('settings.sync.title', { defaultValue: 'Sync & Recovery' })}
      description={sectionDescription}
      icon={<ShieldCheck size={20} />}
    >
      {!sync.isStatusLoaded ? (
        <div className="sync-empty-state">
          {t('common.loading', { defaultValue: 'Loading...' })}
        </div>
      ) : sync.status.state === 'disabled' ? (
        <SyncSetupPanel
          busyAction={sync.busyAction}
          onCreate={sync.handleCreate}
          onJoin={sync.handleJoin}
          onJoinWithPairingToken={sync.handleJoinWithPairingToken}
          onPreviewJoin={sync.handlePreviewJoin}
          onTestProvider={sync.handleTestProvider}
          onUpgradeVault={sync.handleUpgradeRemoteVault}
        />
      ) : (
        <>
          <SyncConnectedPanel
            busyAction={sync.busyAction}
            recoveryKey={sync.recoveryKey}
            requireRecoveryBackupConfirm={sync.requireRecoveryBackupConfirm}
            onAcknowledgeRecoveryBackup={sync.acknowledgeRecoveryBackup}
            status={sync.status}
            lastRunResult={sync.lastRunResult}
            devices={sync.devices}
            activityLogs={sync.activityLogs}
            onChangeMasterPassword={sync.handleChangeMasterPassword}
            onChangePreset={sync.handleChangePreset}
            onUpdateScope={sync.handleUpdateScope}
            onUpgradeCurrentVault={sync.handleUpgradeCurrentVault}
            onUpdateProviderConfig={sync.handleUpdateProviderConfig}
            onRefreshDevices={sync.refreshDevices}
            onRefreshActivityLogs={sync.refreshActivityLogs}
            onRenameDevice={sync.handleRenameDevice}
            onRemoveDevice={sync.handleRemoveDevice}
            onCreatePairingBundle={sync.handleCreatePairingBundle}
            onCopyRecoveryKey={sync.handleCopyRecoveryKey}
            onDisconnect={sync.handleDisconnect}
            onExportRecoveryKey={sync.handleExportRecoveryKey}
            onGenerateRecoveryKey={sync.handleGenerateRecoveryKey}
            onDeleteRecoveryKey={sync.clearRecoveryKey}
            onLock={sync.handleLock}
            onRunNow={sync.handleRunNow}
            onSetPaused={sync.handleSetPaused}
            onUnlock={sync.handleUnlock}
            onUnlockWithRecovery={sync.handleUnlockWithRecovery}
          />
          <SyncConflictCenter
            conflictCount={sync.status.conflictCount}
            disabled={sync.status.state === 'locked'}
          />
        </>
      )}

      {sync.status.state !== 'locked' && (
        <div className="sync-local-backup-drawer">
          <button
            type="button"
            className="sync-local-backup-toggle"
            onClick={() => setShowLocalBackup((prev) => !prev)}
            aria-expanded={showLocalBackup}
          >
            <Archive size={15} />
            <span>
              {t('settings.backup.local_archive_title', {
                defaultValue: 'Offline Encrypted Backup Archive',
              })}
            </span>
          </button>
          {showLocalBackup && (
            <div className="sync-local-backup-body">
              <BackupArchiveActions
                busyAction={backup.busyAction}
                isBackupBlocked={backup.isBackupBlocked}
                includeCredentials={backup.includeCredentials}
                onChangeIncludeCredentials={backup.setIncludeCredentials}
                credentialScopes={backup.credentialScopes}
                onChangeCredentialScopes={backup.setCredentialScopes}
                onExport={backup.handleExportBackup}
                onImport={backup.handleImportBackup}
              />
            </div>
          )}
        </div>
      )}
    </SettingsSection>
  );
}

export default BackupSettingsSection;
