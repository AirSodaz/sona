import { Cloud, CloudOff } from 'lucide-react';
import React from 'react';
import { useTranslation } from 'react-i18next';
import { syncRuntimeService } from '../../services/syncRuntimeService';
import { useSetConfig, useUIConfig } from '../../stores/configStore';
import { Switch } from '../Switch';
import {
  SettingsItem,
  SettingsPageHeader,
  SettingsSection,
  SettingsTabContainer,
} from './SettingsLayout';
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
  const setConfig = useSetConfig();
  const enableCloudSync = useUIConfig().enableCloudSync ?? false;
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

      <SettingsSection>
        <SettingsItem
          id="settings-sync-toggle"
          title={t('settings.sync.enable_cloud_sync', { defaultValue: 'Enable Cloud Sync' })}
          hint={t('settings.sync.enable_cloud_sync_hint', {
            defaultValue:
              'Enable end-to-end encrypted sync across devices and show status capsule in the header.',
          })}
        >
          <Switch
            id="enable-cloud-sync-switch"
            checked={enableCloudSync}
            onChange={(checked) => setConfig({ enableCloudSync: checked })}
          />
        </SettingsItem>
      </SettingsSection>

      {!enableCloudSync ? (
        <div className="sync-disabled-feature-card">
          <div className="sync-disabled-feature-icon">
            <CloudOff size={28} />
          </div>
          <div className="sync-disabled-feature-content">
            <strong>
              {t('settings.sync.disabled_feature_notice', {
                defaultValue:
                  'Cloud sync is currently turned off. Turn it on to configure WebDAV or S3 sync and seamlessly sync transcripts, settings, and encrypted credentials across devices.',
              })}
            </strong>
          </div>
        </div>
      ) : !sync.isStatusLoaded ? (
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
          status={sync.status}
          navRequest={navRequest}
          onChangeMasterPassword={sync.handleChangeMasterPassword}
          onChangePreset={sync.handleChangePreset}
          onUpdateScope={sync.handleUpdateScope}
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
