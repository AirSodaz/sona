import { Cloud } from 'lucide-react';
import React from 'react';
import { useTranslation } from 'react-i18next';
import { syncRuntimeService } from '../../services/syncRuntimeService';
import { SettingsPageHeader, SettingsSection, SettingsTabContainer } from './SettingsLayout';
import { SyncConflictCenter } from './sync/SyncConflictCenter';
import { type SettingsSyncNavRequest, SyncConnectedPanel } from './sync/SyncConnectedPanel';
import { SyncSetupPanel } from './sync/SyncSetupPanel';
import './sync/SyncSettings.css';
import { useSyncController } from './sync/useSyncController';

export type { SettingsSyncNavRequest };

interface SettingsSyncTabProps {
  isVisible?: boolean;
  isPrewarming?: boolean;
  navRequest?: SettingsSyncNavRequest;
}

export function SettingsSyncTab({
  isVisible = true,
  isPrewarming = false,
  navRequest,
}: SettingsSyncTabProps): React.JSX.Element {
  const { t } = useTranslation();
  const sync = useSyncController({ confirmPresetShrink: false });

  React.useEffect(() => {
    if (isVisible || isPrewarming) {
      void syncRuntimeService.refreshStatus();
    }
  }, [isPrewarming, isVisible]);

  return (
    <SettingsTabContainer id="settings-sync-panel" ariaLabelledby="settings-tab-sync">
      <SettingsPageHeader
        icon={<Cloud width={28} height={28} />}
        title={t('settings.sync.title', { defaultValue: 'Cloud Sync' })}
        description={t('settings.sync.page_description', {
          defaultValue: 'End-to-end encrypted synchronization across devices with WebDAV & S3.',
        })}
      />

      {!sync.isStatusLoaded ? (
        <SettingsSection>
          <div className="sync-banner-row">
            <div className="sync-empty-state">
              {t('common.loading', { defaultValue: 'Loading...' })}
            </div>
          </div>
        </SettingsSection>
      ) : sync.status.state === 'disabled' ? (
        <SyncSetupPanel
          busyAction={sync.busyAction}
          onCreate={sync.handleCreate}
          onJoin={sync.handleJoin}
          onJoinWithPairingToken={sync.handleJoinWithPairingToken}
          onPreviewJoin={sync.handlePreviewJoin}
          onTestProvider={sync.handleTestProvider}
          onDiscoverVaults={sync.discoverSyncVaults}
          onUpgradeVault={sync.handleUpgradeRemoteVault}
        />
      ) : (
        <SyncConnectedPanel
          busyAction={sync.busyAction}
          recoveryKey={sync.recoveryKey}
          requireRecoveryBackupConfirm={sync.requireRecoveryBackupConfirm}
          onAcknowledgeRecoveryBackup={sync.acknowledgeRecoveryBackup}
          status={sync.status}
          lastRunResult={sync.lastRunResult}
          devices={sync.devices}
          activityLogs={sync.activityLogs}
          navRequest={navRequest}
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
          conflictCenterSlot={
            <SyncConflictCenter
              conflictCount={sync.status.conflictCount}
              disabled={sync.status.state === 'locked'}
            />
          }
        />
      )}
    </SettingsTabContainer>
  );
}

export default SettingsSyncTab;
